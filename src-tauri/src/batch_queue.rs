#![allow(dead_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MIN_BATCH_CONCURRENCY: usize = 1;
pub const MAX_BATCH_CONCURRENCY: usize = 5;
pub const DEFAULT_COOLDOWN_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BatchInputFormat {
    Auto,
    Multiline,
    Csv,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BatchTaskStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BatchErrorKind {
    QuotaExhausted,
    RateLimited,
    Timeout,
    Transient,
    Fatal,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchTaskItem {
    pub id: String,
    pub index: usize,
    pub prompt: String,
    pub label: Option<String>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    pub status: BatchTaskStatus,
    pub attempts: usize,
    pub max_retries: usize,
    pub assigned_slot: Option<String>,
    #[serde(default)]
    pub attempted_slots: Vec<String>,
    pub result: Option<String>,
    pub error: Option<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchAccountSlot {
    pub provider_id: String,
    pub uuid: String,
    pub label: String,
    pub remaining_quota_pct: f64,
    pub healthy: bool,
    pub cooldown_until_ms: Option<u64>,
    #[serde(default)]
    pub in_flight: usize,
}

impl BatchAccountSlot {
    pub fn slot_key(&self) -> String {
        format!("{}:{}", self.provider_id, self.uuid)
    }

    pub fn is_available(&self, now_ms: u64) -> bool {
        if !self.healthy {
            return false;
        }
        if let Some(until) = self.cooldown_until_ms {
            if now_ms < until {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchQueueConfig {
    pub concurrency: usize,
    pub max_retries: usize,
    pub auto_failover: bool,
    pub cooldown_ms: u64,
}

impl Default for BatchQueueConfig {
    fn default() -> Self {
        Self {
            concurrency: 2,
            max_retries: 2,
            auto_failover: true,
            cooldown_ms: DEFAULT_COOLDOWN_MS,
        }
    }
}

impl BatchQueueConfig {
    pub fn clamped_concurrency(&self) -> usize {
        self.concurrency
            .clamp(MIN_BATCH_CONCURRENCY, MAX_BATCH_CONCURRENCY)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BatchRetryDecision {
    Retried,
    Exhausted,
    FatalFailed,
    IgnoredAlreadySucceeded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchQueueState {
    pub config: BatchQueueConfig,
    pub items: Vec<BatchTaskItem>,
    pub slots: Vec<BatchAccountSlot>,
}

impl BatchQueueState {
    pub fn new(
        items: Vec<BatchTaskItem>,
        slots: Vec<BatchAccountSlot>,
        mut config: BatchQueueConfig,
    ) -> Self {
        config.concurrency = config.clamped_concurrency();
        Self {
            config,
            items,
            slots,
        }
    }

    pub fn running_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == BatchTaskStatus::Running)
            .count()
    }

    /// Assigns the next pending task to the best available quota-weighted slot if below
    /// concurrency cap. Returns `(item_index, slot_key)`.
    pub fn assign_next(&mut self, now_ms: u64) -> Option<(usize, String)> {
        if self.running_count() >= self.config.clamped_concurrency() {
            return None;
        }
        let item_idx = self
            .items
            .iter()
            .position(|item| item.status == BatchTaskStatus::Pending)?;

        let exclude = self.items[item_idx].attempted_slots.clone();
        let slot_idx = pick_best_slot(&self.slots, &exclude, now_ms)
            .or_else(|| {
                if !exclude.is_empty() && !self.config.auto_failover {
                    pick_best_slot(&self.slots, &[], now_ms)
                } else {
                    None
                }
            });

        let Some(slot_idx) = slot_idx else {
            self.items[item_idx].status = BatchTaskStatus::Failed;
            self.items[item_idx].error = Some("所有可用账号槽位均已耗尽或处于冷却中".to_string());
            self.items[item_idx].updated_at_ms = now_ms;
            return None;
        };

        let slot_key = self.slots[slot_idx].slot_key();
        self.slots[slot_idx].in_flight += 1;
        let item = &mut self.items[item_idx];
        item.status = BatchTaskStatus::Running;
        item.attempts += 1;
        item.assigned_slot = Some(slot_key.clone());
        if !item.attempted_slots.contains(&slot_key) {
            item.attempted_slots.push(slot_key.clone());
        }
        item.updated_at_ms = now_ms;
        Some((item_idx, slot_key))
    }

    /// Records a succeeded result. Idempotent: never overwrites an already-succeeded item.
    pub fn mark_succeeded(&mut self, item_idx: usize, output: String, now_ms: u64) -> bool {
        let assigned_key = {
            let Some(item) = self.items.get_mut(item_idx) else {
                return false;
            };
            if item.status == BatchTaskStatus::Succeeded {
                return false;
            }
            let key = item.assigned_slot.clone();
            item.status = BatchTaskStatus::Succeeded;
            item.result = Some(output);
            item.error = None;
            item.updated_at_ms = now_ms;
            key
        };
        if let Some(ref key) = assigned_key {
            self.decrement_in_flight(key);
        }
        true
    }

    /// Records a failure and decides whether to failover-retry on another healthy slot.
    /// Never re-runs an item that already succeeded.
    pub fn mark_failed(
        &mut self,
        item_idx: usize,
        error: String,
        kind: BatchErrorKind,
        now_ms: u64,
    ) -> BatchRetryDecision {
        let Some(item_status) = self.items.get(item_idx).map(|i| i.status) else {
            return BatchRetryDecision::Exhausted;
        };
        if item_status == BatchTaskStatus::Succeeded {
            return BatchRetryDecision::IgnoredAlreadySucceeded;
        }

        let assigned_key = self.items[item_idx].assigned_slot.clone();
        if let Some(ref key) = assigned_key {
            self.decrement_in_flight(key);
            if let Some(slot) = self.slots.iter_mut().find(|s| &s.slot_key() == key) {
                match kind {
                    BatchErrorKind::QuotaExhausted => {
                        slot.remaining_quota_pct = 0.0;
                        slot.cooldown_until_ms = Some(now_ms.saturating_add(self.config.cooldown_ms));
                    }
                    BatchErrorKind::RateLimited | BatchErrorKind::Timeout => {
                        slot.cooldown_until_ms = Some(now_ms.saturating_add(self.config.cooldown_ms));
                    }
                    BatchErrorKind::Transient | BatchErrorKind::Fatal => {}
                }
            }
        }

        let retryable = matches!(
            kind,
            BatchErrorKind::QuotaExhausted
                | BatchErrorKind::RateLimited
                | BatchErrorKind::Timeout
                | BatchErrorKind::Transient
        );
        if !retryable {
            let item = &mut self.items[item_idx];
            item.status = BatchTaskStatus::Failed;
            item.error = Some(error);
            item.updated_at_ms = now_ms;
            return BatchRetryDecision::FatalFailed;
        }

        let max_allowed_attempts = 1 + self.items[item_idx].max_retries.min(self.config.max_retries);
        let can_retry = self.config.auto_failover && self.items[item_idx].attempts < max_allowed_attempts;
        if can_retry {
            let exclude = &self.items[item_idx].attempted_slots;
            if pick_best_slot(&self.slots, exclude, now_ms).is_some() {
                let item = &mut self.items[item_idx];
                item.status = BatchTaskStatus::Pending;
                item.assigned_slot = None;
                item.error = Some(error);
                item.updated_at_ms = now_ms;
                return BatchRetryDecision::Retried;
            }
        }

        let item = &mut self.items[item_idx];
        item.status = BatchTaskStatus::Failed;
        item.error = Some(format!("{error}（无更多可切换的健康槽位或已达重试上限）"));
        item.updated_at_ms = now_ms;
        BatchRetryDecision::Exhausted
    }

    fn decrement_in_flight(&mut self, slot_key: &str) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.slot_key() == slot_key) {
            slot.in_flight = slot.in_flight.saturating_sub(1);
        }
    }

    /// Exports task items as RFC 4180 CSV. When `escape_formulas` is true, prefixes cells
    /// starting with `=`, `+`, `-`, `@`, `\t`, or `\r` with `'` to prevent spreadsheet formula injection.
    pub fn export_csv(&self, escape_formulas: bool) -> String {
        export_results_csv(&self.items, escape_formulas)
    }

    pub fn export_markdown_table(&self) -> String {
        export_results_markdown(&self.items)
    }
}

/// Picks the best available healthy slot favoring highest remaining quota and lowest in-flight count.
/// Deterministic tie-breaking by `in_flight` asc, `remaining_quota_pct` desc, `slot_key` asc.
pub fn pick_best_slot(
    slots: &[BatchAccountSlot],
    exclude_keys: &[String],
    now_ms: u64,
) -> Option<usize> {
    let mut best: Option<(usize, f64, usize, f64, String)> = None;
    for (idx, slot) in slots.iter().enumerate() {
        if !slot.is_available(now_ms) {
            continue;
        }
        let key = slot.slot_key();
        if exclude_keys.iter().any(|ex| ex == &key) {
            continue;
        }
        let quota = if slot.remaining_quota_pct.is_finite() {
            slot.remaining_quota_pct.clamp(0.0, 100.0)
        } else {
            0.0
        };
        // Higher remaining quota and lower in-flight count yield a higher effective score.
        // Add a small base (+1.0) so healthy 0%-unknown slots remain routable only after funded ones.
        let score = (quota + 1.0) / (1.0 + slot.in_flight as f64);
        let candidate = (idx, score, slot.in_flight, quota, key);
        let replace = match &best {
            None => true,
            Some((_, best_score, best_flight, best_quota, best_key)) => {
                candidate.1.total_cmp(best_score).is_gt()
                    || (candidate.1.total_cmp(best_score).is_eq()
                        && (candidate.2 < *best_flight
                            || (candidate.2 == *best_flight
                                && (candidate.3.total_cmp(best_quota).is_gt()
                                    || (candidate.3.total_cmp(best_quota).is_eq()
                                        && candidate.4 < *best_key)))))
            }
        };
        if replace {
            best = Some(candidate);
        }
    }
    best.map(|(idx, _, _, _, _)| idx)
}

pub fn classify_batch_error(message: &str) -> BatchErrorKind {
    let lower = message.to_ascii_lowercase();
    if lower.contains("quota")
        || lower.contains("insufficient_quota")
        || lower.contains("credit")
        || lower.contains("billing")
        || message.contains("配额")
        || message.contains("额度耗尽")
        || message.contains("余额不足")
    {
        return BatchErrorKind::QuotaExhausted;
    }
    if lower.contains("429")
        || lower.contains("rate limit")
        || lower.contains("too many requests")
        || message.contains("限流")
    {
        return BatchErrorKind::RateLimited;
    }
    if lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("deadline")
        || message.contains("超时")
    {
        return BatchErrorKind::Timeout;
    }
    if lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
        || lower.contains("connection reset")
        || lower.contains("network")
    {
        return BatchErrorKind::Transient;
    }
    BatchErrorKind::Fatal
}

pub fn parse_batch_input(
    input: &str,
    format: BatchInputFormat,
    max_retries: usize,
) -> Result<Vec<BatchTaskItem>, String> {
    let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input).trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    match format {
        BatchInputFormat::Multiline => Ok(parse_multiline_tasks(trimmed, max_retries)),
        BatchInputFormat::Csv => parse_csv_tasks(trimmed, max_retries),
        BatchInputFormat::Auto => {
            let first_line = trimmed.lines().next().unwrap_or("");
            let looks_csv = first_line.contains(',')
                && (looks_like_csv_header(first_line) || first_line.trim_start().starts_with('"'));
            if looks_csv {
                parse_csv_tasks(trimmed, max_retries)
            } else {
                Ok(parse_multiline_tasks(trimmed, max_retries))
            }
        }
    }
}

pub fn parse_multiline_tasks(input: &str, max_retries: usize) -> Vec<BatchTaskItem> {
    let cleaned = input.strip_prefix('\u{feff}').unwrap_or(input);
    cleaned
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .enumerate()
        .map(|(index, prompt)| BatchTaskItem {
            id: Uuid::new_v4().to_string(),
            index,
            prompt: prompt.to_string(),
            label: None,
            metadata: BTreeMap::new(),
            status: BatchTaskStatus::Pending,
            attempts: 0,
            max_retries,
            assigned_slot: None,
            attempted_slots: Vec::new(),
            result: None,
            error: None,
            updated_at_ms: 0,
        })
        .collect()
}

pub fn parse_csv_tasks(input: &str, max_retries: usize) -> Result<Vec<BatchTaskItem>, String> {
    let cleaned = input.strip_prefix('\u{feff}').unwrap_or(input);
    let rows = parse_csv_rows(cleaned)?;
    let non_empty: Vec<Vec<String>> = rows
        .into_iter()
        .filter(|row| row.iter().any(|cell| !cell.trim().is_empty()))
        .collect();
    if non_empty.is_empty() {
        return Ok(Vec::new());
    }

    let first_is_header = non_empty[0]
        .iter()
        .any(|cell| is_prompt_header(cell) || is_label_header(cell));

    let (headers, data_rows, prompt_col, label_col) = if first_is_header {
        let headers: Vec<String> = non_empty[0].iter().map(|h| h.trim().to_string()).collect();
        let prompt_col = headers
            .iter()
            .position(|h| is_prompt_header(h))
            .unwrap_or(0);
        let label_col = headers
            .iter()
            .position(|h| is_label_header(h))
            .filter(|&col| col != prompt_col);
        (headers, &non_empty[1..], prompt_col, label_col)
    } else {
        (Vec::new(), &non_empty[..], 0usize, None)
    };

    let mut items = Vec::new();
    for row in data_rows {
        let prompt = row.get(prompt_col).map(|s| s.trim()).unwrap_or("");
        if prompt.is_empty() {
            continue;
        }
        let label = label_col
            .and_then(|c| row.get(c))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let mut metadata = BTreeMap::new();
        if !headers.is_empty() {
            for (col_idx, header) in headers.iter().enumerate() {
                if col_idx == prompt_col || Some(col_idx) == label_col || header.is_empty() {
                    continue;
                }
                if let Some(val) = row.get(col_idx) {
                    let trimmed_val = val.trim();
                    if !trimmed_val.is_empty() {
                        metadata.insert(header.clone(), trimmed_val.to_string());
                    }
                }
            }
        }
        items.push(BatchTaskItem {
            id: Uuid::new_v4().to_string(),
            index: items.len(),
            prompt: prompt.to_string(),
            label,
            metadata,
            status: BatchTaskStatus::Pending,
            attempts: 0,
            max_retries,
            assigned_slot: None,
            attempted_slots: Vec::new(),
            result: None,
            error: None,
            updated_at_ms: 0,
        });
    }
    Ok(items)
}

fn looks_like_csv_header(line: &str) -> bool {
    let parts: Vec<&str> = line.split(',').collect();
    parts
        .iter()
        .any(|part| is_prompt_header(part.trim_matches('"')) || is_label_header(part.trim_matches('"')))
}

fn is_prompt_header(raw: &str) -> bool {
    let norm = raw.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "prompt" | "task" | "input" | "query" | "message" | "question" | "问题" | "任务" | "提示词" | "内容"
    )
}

fn is_label_header(raw: &str) -> bool {
    let norm = raw.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "label" | "name" | "title" | "id" | "tag" | "标签" | "名称" | "标题"
    )
}

/// RFC 4180 compliant CSV parser supporting quoted fields, escaped quotes (`""`),
/// embedded commas, and embedded newlines.
fn parse_csv_rows(input: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut current_field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current_field.push(ch);
            }
        } else {
            match ch {
                '"' if current_field.is_empty() => in_quotes = true,
                ',' => {
                    current_row.push(std::mem::take(&mut current_field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push(std::mem::take(&mut current_row));
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push(std::mem::take(&mut current_row));
                }
                _ => current_field.push(ch),
            }
        }
    }

    if in_quotes {
        return Err("CSV 格式错误：存在未闭合的双引号".to_string());
    }
    if !current_field.is_empty() || !current_row.is_empty() {
        current_row.push(current_field);
        rows.push(current_row);
    }
    Ok(rows)
}

pub fn csv_escape_cell(raw: &str, escape_formulas: bool) -> String {
    let guarded = if escape_formulas && is_formula_prefix(raw) {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn is_formula_prefix(raw: &str) -> bool {
    raw.chars()
        .next()
        .is_some_and(|ch| matches!(ch, '=' | '+' | '-' | '@' | '\t' | '\r'))
}

pub fn export_results_csv(items: &[BatchTaskItem], escape_formulas: bool) -> String {
    let mut out = String::from("index,label,status,attempts,assigned_slot,prompt,result,error\n");
    for item in items {
        let status = match item.status {
            BatchTaskStatus::Pending => "pending",
            BatchTaskStatus::Running => "running",
            BatchTaskStatus::Succeeded => "succeeded",
            BatchTaskStatus::Failed => "failed",
        };
        let fields = [
            (item.index + 1).to_string(),
            item.label.clone().unwrap_or_default(),
            status.to_string(),
            item.attempts.to_string(),
            item.assigned_slot.clone().unwrap_or_default(),
            item.prompt.clone(),
            item.result.clone().unwrap_or_default(),
            item.error.clone().unwrap_or_default(),
        ];
        let line: Vec<String> = fields
            .iter()
            .map(|f| csv_escape_cell(f, escape_formulas))
            .collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

fn md_escape_cell(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('|', "\\|")
        .replace('\n', "<br>")
}

pub fn export_results_markdown(items: &[BatchTaskItem]) -> String {
    let mut out = String::from("| # | 标签 | 状态 | 重试 | 槽位 | 任务 | 结果 / 错误 |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
    for item in items {
        let status = match item.status {
            BatchTaskStatus::Pending => "待执行",
            BatchTaskStatus::Running => "执行中",
            BatchTaskStatus::Succeeded => "已完成",
            BatchTaskStatus::Failed => "失败",
        };
        let outcome = item
            .result
            .as_deref()
            .or(item.error.as_deref())
            .unwrap_or("");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            item.index + 1,
            md_escape_cell(item.label.as_deref().unwrap_or("-")),
            status,
            item.attempts,
            md_escape_cell(item.assigned_slot.as_deref().unwrap_or("-")),
            md_escape_cell(&item.prompt),
            md_escape_cell(outcome),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_slots() -> Vec<BatchAccountSlot> {
        vec![
            BatchAccountSlot {
                provider_id: "openai".into(),
                uuid: "a".into(),
                label: "Slot A".into(),
                remaining_quota_pct: 90.0,
                healthy: true,
                cooldown_until_ms: None,
                in_flight: 0,
            },
            BatchAccountSlot {
                provider_id: "openai".into(),
                uuid: "b".into(),
                label: "Slot B".into(),
                remaining_quota_pct: 40.0,
                healthy: true,
                cooldown_until_ms: None,
                in_flight: 0,
            },
            BatchAccountSlot {
                provider_id: "claude".into(),
                uuid: "c".into(),
                label: "Slot C".into(),
                remaining_quota_pct: 99.0,
                healthy: false,
                cooldown_until_ms: None,
                in_flight: 0,
            },
        ]
    }

    #[test]
    fn parses_multiline_ignoring_blanks() {
        let items = parse_multiline_tasks("\n  任务一 \r\n\n  任务二\n   \n", 2);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].prompt, "任务一");
        assert_eq!(items[1].prompt, "任务二");
        assert_eq!(items[0].index, 0);
        assert_eq!(items[1].index, 1);
    }

    #[test]
    fn parses_csv_with_headers_quotes_and_embedded_newlines() {
        let csv = "\u{feff}label,prompt,note\n\"Row, 1\",\"Say \"\"hi\"\"\nline 2\",alpha\nRow 2,Summarize Q3,beta\n";
        let items = parse_csv_tasks(csv, 2).expect("valid csv");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label.as_deref(), Some("Row, 1"));
        assert_eq!(items[0].prompt, "Say \"hi\"\nline 2");
        assert_eq!(items[0].metadata.get("note").map(String::as_str), Some("alpha"));
        assert_eq!(items[1].label.as_deref(), Some("Row 2"));
        assert_eq!(items[1].prompt, "Summarize Q3");
    }

    #[test]
    fn rejects_unclosed_csv_quotes() {
        assert!(parse_csv_tasks("label,prompt\n1,\"unclosed", 1).is_err());
    }

    #[test]
    fn quota_weighted_picker_favors_healthy_high_quota_low_inflight() {
        let mut slots = test_slots();
        // Unhealthy slot C (99%) must be skipped; A (90%) beats B (40%).
        assert_eq!(pick_best_slot(&slots, &[], 1000), Some(0));

        // Once A has 2 in-flight requests, effective score drops below idle B.
        slots[0].in_flight = 2; // 91 / 3 = 30.33 vs B: 41 / 1 = 41.0
        assert_eq!(pick_best_slot(&slots, &[], 1000), Some(1));

        // Cooling down B sends traffic back to A.
        slots[1].cooldown_until_ms = Some(5000);
        assert_eq!(pick_best_slot(&slots, &[], 1000), Some(0));
        assert_eq!(pick_best_slot(&slots, &[], 6000), Some(1));
    }

    #[test]
    fn failover_retries_skip_exhausted_slot_and_never_rerun_succeeded() {
        let items = parse_multiline_tasks("Task 1\nTask 2", 2);
        let slots = test_slots();
        let mut queue = BatchQueueState::new(
            items,
            slots,
            BatchQueueConfig {
                concurrency: 2,
                max_retries: 2,
                auto_failover: true,
                cooldown_ms: 30_000,
            },
        );

        let (idx0, slot0) = queue.assign_next(1000).expect("assign task 1");
        assert_eq!(idx0, 0);
        assert_eq!(slot0, "openai:a");

        // Mark quota exhausted on slot A -> must retry on slot B.
        let decision = queue.mark_failed(idx0, "insufficient_quota".into(), BatchErrorKind::QuotaExhausted, 1100);
        assert_eq!(decision, BatchRetryDecision::Retried);
        assert_eq!(queue.items[0].status, BatchTaskStatus::Pending);

        let (idx0_retry, slot_retry) = queue.assign_next(1200).expect("retry task 1");
        assert_eq!(idx0_retry, 0);
        assert_eq!(slot_retry, "openai:b");
        assert!(queue.mark_succeeded(idx0_retry, "OK!".into(), 1300));
        // Already succeeded items must ignore late failures or duplicate completions.
        assert!(!queue.mark_succeeded(idx0_retry, "LATE".into(), 1400));
        assert_eq!(
            queue.mark_failed(idx0_retry, "timeout".into(), BatchErrorKind::Timeout, 1500),
            BatchRetryDecision::IgnoredAlreadySucceeded
        );
        assert_eq!(queue.items[0].result.as_deref(), Some("OK!"));

        // Task 2 fails because slot A is exhausted (0% + cooldown) and slot B gets rate limited with no healthy slots left.
        let (idx1, slot1) = queue.assign_next(1600).expect("assign task 2");
        assert_eq!(idx1, 1);
        assert_eq!(slot1, "openai:b");
        let exhausted = queue.mark_failed(idx1, "HTTP 429 rate limit".into(), BatchErrorKind::RateLimited, 1700);
        assert_eq!(exhausted, BatchRetryDecision::Exhausted);
        assert_eq!(queue.items[1].status, BatchTaskStatus::Failed);
    }

    #[test]
    fn export_csv_and_markdown_escape_special_chars_and_formulas() {
        let mut items = parse_multiline_tasks("Explain \"a, b\" | line", 1);
        items[0].label = Some("=SUM(A1:A2)".into());
        items[0].status = BatchTaskStatus::Succeeded;
        items[0].attempts = 1;
        items[0].assigned_slot = Some("openai:a".into());
        items[0].result = Some("line1\nline2 | ok".into());

        let csv_safe = export_results_csv(&items, true);
        assert!(csv_safe.contains("'=SUM(A1:A2)"));
        assert!(csv_safe.contains("\"Explain \"\"a, b\"\" | line\""));

        let csv_raw = export_results_csv(&items, false);
        assert!(csv_raw.contains(",=SUM(A1:A2),"));

        let md = export_results_markdown(&items);
        assert!(md.contains("Explain \"a, b\" \\| line"));
        assert!(md.contains("line1<br>line2 \\| ok"));
    }
}
