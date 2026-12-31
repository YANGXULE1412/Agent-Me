use super::*;
use crate::storage::{AccountUsageSample, ScheduledTaskRecord, ScheduledTaskSchedule};
use std::sync::atomic::{AtomicBool, Ordering};

static SCHEDULE_TICK_BUSY: AtomicBool = AtomicBool::new(false);
static RUNNING_SCHEDULED_TASKS: std::sync::OnceLock<std::sync::Mutex<HashSet<String>>> =
  std::sync::OnceLock::new();

struct ScheduledTaskRunGuard(String);

impl ScheduledTaskRunGuard {
  fn try_acquire(task_id: &str) -> Option<Self> {
    let set = RUNNING_SCHEDULED_TASKS.get_or_init(|| std::sync::Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    if guard.insert(task_id.to_string()) {
      Some(Self(task_id.to_string()))
    } else {
      None
    }
  }

  fn is_running(task_id: &str) -> bool {
    RUNNING_SCHEDULED_TASKS
      .get()
      .map(|set| {
        set
          .lock()
          .unwrap_or_else(|e| e.into_inner())
          .contains(task_id)
      })
      .unwrap_or(false)
  }
}

impl Drop for ScheduledTaskRunGuard {
  fn drop(&mut self) {
    if let Some(set) = RUNNING_SCHEDULED_TASKS.get() {
      let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
      guard.remove(&self.0);
    }
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsageStat {
  pub provider_id: ProviderId,
  pub account_uuid: String,
  pub alias: String,
  pub call_count: u64,
  pub success_count: u64,
  pub avg_latency_ms: u64,
  pub max_latency_ms: u64,
  pub last_used_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsageMetricsSummary {
  pub days: u32,
  pub total_calls: u64,
  pub total_success: u64,
  pub avg_latency_ms: u64,
  pub rows: Vec<AccountUsageStat>,
}

/// Convert UNIX epoch milliseconds into `(day_key, hour, minute)` for local scheduling.
pub(super) fn current_local_clock(now_ms_val: u64) -> (i64, u8, u8) {
  #[cfg(all(unix, target_pointer_width = "64"))]
  {
    use std::ffi::{c_char, c_int, c_long};
    #[repr(C)]
    #[allow(dead_code)]
    struct UnixTm {
      tm_sec: c_int,
      tm_min: c_int,
      tm_hour: c_int,
      tm_mday: c_int,
      tm_mon: c_int,
      tm_year: c_int,
      tm_wday: c_int,
      tm_yday: c_int,
      tm_isdst: c_int,
      tm_gmtoff: c_long,
      tm_zone: *const c_char,
    }
    extern "C" {
      fn localtime_r(timep: *const i64, result: *mut UnixTm) -> *mut UnixTm;
    }
    let epoch_secs = (now_ms_val / 1000) as i64;
    let mut tm = std::mem::MaybeUninit::<UnixTm>::zeroed();
    let ptr = unsafe { localtime_r(&epoch_secs, tm.as_mut_ptr()) };
    if !ptr.is_null() {
      let tm = unsafe { tm.assume_init() };
      let year = (tm.tm_year as i64) + 1900;
      let month = (tm.tm_mon as i64) + 1;
      let day = tm.tm_mday as i64;
      if year >= 1970 && (1..=12).contains(&month) && (1..=31).contains(&day) {
        let day_key = year * 10_000 + month * 100 + day;
        let hr = (tm.tm_hour.clamp(0, 23)) as u8;
        let mn = (tm.tm_min.clamp(0, 59)) as u8;
        return (day_key, hr, mn);
      }
    }
  }
  #[cfg(windows)]
  {
    #[repr(C)]
    #[allow(dead_code, non_snake_case)]
    struct WinFileTime {
      dwLowDateTime: u32,
      dwHighDateTime: u32,
    }
    #[repr(C)]
    #[allow(dead_code, non_snake_case)]
    struct WinSystemTime {
      wYear: u16,
      wMonth: u16,
      wDayOfWeek: u16,
      wDay: u16,
      wHour: u16,
      wMinute: u16,
      wSecond: u16,
      wMilliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
      fn FileTimeToSystemTime(
        lpFileTime: *const WinFileTime,
        lpSystemTime: *mut WinSystemTime,
      ) -> i32;
      fn SystemTimeToTzSpecificLocalTime(
        lpTimeZoneInformation: *const core::ffi::c_void,
        lpUniversalTime: *const WinSystemTime,
        lpLocalTime: *mut WinSystemTime,
      ) -> i32;
    }
    let ft_ticks = now_ms_val.saturating_mul(10_000).saturating_add(116_444_736_000_000_000);
    let ft = WinFileTime {
      dwLowDateTime: ft_ticks as u32,
      dwHighDateTime: (ft_ticks >> 32) as u32,
    };
    let mut utc_st = std::mem::MaybeUninit::<WinSystemTime>::zeroed();
    let mut st = std::mem::MaybeUninit::<WinSystemTime>::zeroed();
    let converted = unsafe {
      FileTimeToSystemTime(&ft, utc_st.as_mut_ptr()) != 0
        && SystemTimeToTzSpecificLocalTime(
          core::ptr::null(),
          utc_st.as_ptr(),
          st.as_mut_ptr(),
        ) != 0
    };
    if converted {
      let st = unsafe { st.assume_init() };
      if st.wYear >= 1970 && (1..=12).contains(&st.wMonth) && (1..=31).contains(&st.wDay) {
        let day_key =
          (st.wYear as i64) * 10_000 + (st.wMonth as i64) * 100 + (st.wDay as i64);
        return (day_key, (st.wHour as u8).min(23), (st.wMinute as u8).min(59));
      }
    }
  }
  let secs = (now_ms_val / 1000) as i64;
  let day_key = secs / 86_400;
  let rem = secs.rem_euclid(86_400);
  let hour = (rem / 3600) as u8;
  let minute = ((rem % 3600) / 60) as u8;
  (day_key, hour, minute)
}

pub(super) fn is_scheduled_task_due_with_clock<F>(
  task: &ScheduledTaskRecord,
  now_ms_val: u64,
  clock_at: F,
) -> bool
where
  F: Fn(u64) -> (i64, u8, u8),
{
  let has_monitor = task
    .monitor_url
    .as_deref()
    .map(str::trim)
    .is_some_and(|s| !s.is_empty());
  if !task.enabled || (task.prompt.trim().is_empty() && !has_monitor) {
    return false;
  }
  match &task.schedule {
    ScheduledTaskSchedule::Daily { hour, minute } => {
      let (local_day_key, local_hour, local_min) = clock_at(now_ms_val);
      let target_mins = (*hour as u16).min(23) * 60 + (*minute as u16).min(59);
      let current_mins = (local_hour as u16).min(23) * 60 + (local_min as u16).min(59);
      if current_mins < target_mins {
        return false;
      }
      if let Some(last_ms) = task.last_run_at_ms {
        let (last_day_key, _, _) = clock_at(last_ms);
        if last_day_key >= local_day_key {
          return false;
        }
      }
      true
    }
    ScheduledTaskSchedule::Interval { every_mins } => {
      let mins = (*every_mins).clamp(1, 10_080) as u64;
      let interval_ms = mins * 60_000;
      match task.last_run_at_ms {
        Some(last_ms) => now_ms_val.saturating_sub(last_ms) >= interval_ms,
        None => true,
      }
    }
  }
}

#[cfg(test)]
pub(super) fn is_scheduled_task_due(
  task: &ScheduledTaskRecord,
  now_ms_val: u64,
  local_hour: u8,
  local_min: u8,
  local_day_key: i64,
) -> bool {
  is_scheduled_task_due_with_clock(task, now_ms_val, |ts_ms| {
    if ts_ms == now_ms_val {
      (local_day_key, local_hour, local_min)
    } else {
      let diff_secs = (now_ms_val.saturating_sub(ts_ms) / 1000) as i64;
      let days_ago = diff_secs / 86_400;
      (local_day_key - days_ago, local_hour, local_min)
    }
  })
}

pub(super) fn find_best_failover_account_locked(
  locked: &InnerState,
  provider_id: &ProviderId,
  exclude_uuid: &str,
  low_quota_threshold_pct: u8,
) -> Option<AccountKey> {
  if provider_id.is_external() {
    return None;
  }
  let now = now_ms();
  let mut candidates: Vec<(bool, u8, String)> = locked
    .store
    .accounts
    .iter()
    .filter(|acc| {
      &acc.provider_id == provider_id
        && acc.uuid != exclude_uuid
        && acc.auth_state == AuthState::Authenticated
    })
    .filter_map(|acc| {
      let key = AccountKey {
        provider_id: acc.provider_id.clone(),
        uuid: acc.uuid.clone(),
      };
      if locked
        .account_cooldown_until_ms
        .get(&key)
        .is_some_and(|until| *until > now)
      {
        return None;
      }
      let eval = evaluate_account_quota(acc);
      if eval.depleted {
        return None;
      }
      let remaining_pct = 100u8.saturating_sub(eval.effective_used_pct);
      let above_threshold = low_quota_threshold_pct == 0 || remaining_pct > low_quota_threshold_pct;
      Some((!above_threshold, eval.effective_used_pct, acc.uuid.clone()))
    })
    .collect();

  candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
  candidates.into_iter().next().map(|(_, _, uuid)| AccountKey {
    provider_id: provider_id.clone(),
    uuid,
  })
}

pub(super) fn aggregate_usage_metrics(
  accounts: &[AccountRecord],
  external_agents: &[ExternalAgentRecord],
  samples: &[AccountUsageSample],
  now_ms_val: u64,
  days: u32,
) -> AccountUsageMetricsSummary {
  let clean_days = days.clamp(1, 30);
  let cutoff_ms = now_ms_val.saturating_sub((clean_days as u64) * 24 * 60 * 60 * 1000);

  let mut agg: HashMap<(ProviderId, String), (u64, u64, u128, u64, u64)> = HashMap::new();
  for s in samples {
    if s.timestamp_ms < cutoff_ms {
      continue;
    }
    let entry = agg
      .entry((s.provider_id.clone(), s.account_uuid.clone()))
      .or_insert((0, 0, 0, 0, 0));
    entry.0 += 1;
    if s.ok {
      entry.1 += 1;
    }
    entry.2 += s.latency_ms as u128;
    entry.3 = entry.3.max(s.latency_ms);
    entry.4 = entry.4.max(s.timestamp_ms);
  }

  let mut total_calls: u64 = 0;
  let mut total_success: u64 = 0;
  let mut total_latency: u128 = 0;
  let mut rows: Vec<AccountUsageStat> = Vec::with_capacity(agg.len());

  for ((pid, uuid), (call_count, success_count, sum_lat, max_lat, last_used)) in agg {
    total_calls += call_count;
    total_success += success_count;
    total_latency += sum_lat;
    let alias = if pid.is_external() {
      external_agents
        .iter()
        .find(|e| e.id == uuid && e.account_key().provider_id == pid)
        .map(|e| e.name.clone())
        .unwrap_or_else(|| "外部成员".to_string())
    } else {
      accounts
        .iter()
        .find(|a| a.provider_id == pid && a.uuid == uuid)
        .map(|a| a.alias.clone())
        .unwrap_or_else(|| "已移除账号".to_string())
    };
    let avg_latency_ms = if call_count > 0 {
      (sum_lat / call_count as u128) as u64
    } else {
      0
    };
    rows.push(AccountUsageStat {
      provider_id: pid,
      account_uuid: uuid,
      alias,
      call_count,
      success_count,
      avg_latency_ms,
      max_latency_ms: max_lat,
      last_used_at_ms: last_used,
    });
  }

  rows.sort_by(|a, b| {
    b.call_count
      .cmp(&a.call_count)
      .then_with(|| a.avg_latency_ms.cmp(&b.avg_latency_ms))
  });

  AccountUsageMetricsSummary {
    days: clean_days,
    total_calls,
    total_success,
    avg_latency_ms: if total_calls > 0 {
      (total_latency / total_calls as u128) as u64
    } else {
      0
    },
    rows,
  }
}

impl SessionManager {
  pub async fn update_failover_rules(
    &self,
    app: &AppHandle,
    low_quota_alert_threshold_pct: u8,
    auto_failover_enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let clamped = low_quota_alert_threshold_pct.clamp(0, 95);
    let (save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.low_quota_alert_threshold_pct = clamped;
      locked.store.settings.auto_failover_enabled = auto_failover_enabled;
      self.mark_store_dirty();
      locked.notice = Some("已保存低额告警与故障转移规则".to_string());
      (
        self.bump_store_disk_revision(),
        Self::snapshot_from_locked(&locked),
      )
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub(super) async fn record_usage_sample(
    &self,
    _app: &AppHandle,
    key: &AccountKey,
    latency_ms: u64,
    ok: bool,
    source: &str,
  ) {
    let now = now_ms();
    let seven_days_ago_ms = now.saturating_sub(7 * 24 * 60 * 60 * 1000);
    let mut locked = self.inner.lock().await;
    locked.store.usage_metrics.retain(|m| m.timestamp_ms >= seven_days_ago_ms);
    locked.store.usage_metrics.push(AccountUsageSample {
      provider_id: key.provider_id.clone(),
      account_uuid: key.uuid.clone(),
      timestamp_ms: now,
      latency_ms,
      ok,
      source: source.to_string(),
    });
    if locked.store.usage_metrics.len() > 2000 {
      let excess = locked.store.usage_metrics.len() - 2000;
      locked.store.usage_metrics.drain(0..excess);
    }
    self.schedule_debounced_store_save();
    self.mark_store_dirty();
  }

  pub async fn get_account_usage_metrics(&self, days: Option<u32>) -> AccountUsageMetricsSummary {
    let locked = self.inner.lock().await;
    aggregate_usage_metrics(
      &locked.store.accounts,
      &locked.store.external_agents,
      &locked.store.usage_metrics,
      now_ms(),
      days.unwrap_or(7),
    )
  }

  pub async fn upsert_scheduled_task(
    &self,
    app: &AppHandle,
    mut task: ScheduledTaskRecord,
  ) -> Result<ManagerSnapshot, String> {
    let clean_title = task.title.trim().chars().take(60).collect::<String>();
    if clean_title.is_empty() {
      return Err("请输入定时任务名称".to_string());
    }
    let clean_monitor_url = match task
      .monitor_url
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      Some(raw) => Some(crate::builtin_browser::normalize_browser_url(raw)?),
      None => None,
    };
    let clean_monitor_condition = task
      .monitor_condition
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(240).collect::<String>());
    let clean_prompt = task.prompt.trim().chars().take(4000).collect::<String>();
    if clean_prompt.is_empty() && clean_monitor_url.is_none() {
      return Err("请输入定时发送的指令内容".to_string());
    }
    let clean_uuid = if clean_monitor_url.is_some() && task.account_uuid.trim() == "builtin_monitor" {
      "builtin_monitor".to_string()
    } else {
      normalize_uuid(&task.account_uuid).ok_or_else(|| "请选择有效的执行账号".to_string())?
    };
    task.title = clean_title;
    task.prompt = clean_prompt;
    task.account_uuid = clean_uuid;
    task.monitor_url = clean_monitor_url;
    task.monitor_condition = clean_monitor_condition;
    task.mcp_server_ids = task
      .mcp_server_ids
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .take(32)
      .collect();
    task.mcp_allowed_tools = task
      .mcp_allowed_tools
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .take(128)
      .collect();
    task.schedule = match task.schedule {
      ScheduledTaskSchedule::Daily { hour, minute } => ScheduledTaskSchedule::Daily {
        hour: hour.min(23),
        minute: minute.min(59),
      },
      ScheduledTaskSchedule::Interval { every_mins } => ScheduledTaskSchedule::Interval {
        every_mins: every_mins.clamp(1, 10_080),
      },
    };

    let (save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let account_exists = task.account_uuid == "builtin_monitor"
        || if task.provider_id.is_external() {
          locked
            .store
            .external_agents
            .iter()
            .any(|e| e.id == task.account_uuid && e.account_key().provider_id == task.provider_id)
        } else {
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == task.provider_id && a.uuid == task.account_uuid)
        };
      if !account_exists {
        return Err("所选执行账号不存在，请重新选择".to_string());
      }

      if task.id.trim().is_empty() {
        if locked.store.scheduled_tasks.len() >= 200 {
          return Err("定时任务数量已达上限（200 条）".to_string());
        }
        task.id = Uuid::new_v4().hyphenated().to_string();
        task.created_at_ms = now_ms();
        task.last_run_at_ms = None;
        task.last_status = None;
        task.last_summary = None;
        task.last_content_hash = None;
        task.last_excerpt = None;
        task.prev_excerpt = None;
        locked.store.scheduled_tasks.push(task);
      } else if let Some(existing) = locked
        .store
        .scheduled_tasks
        .iter_mut()
        .find(|t| t.id == task.id)
      {
        let monitor_changed = existing.monitor_url != task.monitor_url;
        existing.title = task.title;
        existing.provider_id = task.provider_id;
        existing.account_uuid = task.account_uuid;
        existing.prompt = task.prompt;
        existing.schedule = task.schedule;
        existing.enabled = task.enabled;
        existing.auto_failover_on_limit = task.auto_failover_on_limit;
        existing.notify_on_finish = task.notify_on_finish;
        existing.monitor_url = task.monitor_url;
        existing.monitor_condition = task.monitor_condition;
        existing.notify_im_channels = task.notify_im_channels;
        existing.mcp_server_ids = task.mcp_server_ids;
        existing.mcp_allowed_tools = task.mcp_allowed_tools;
        if monitor_changed {
          existing.last_content_hash = None;
          existing.last_excerpt = None;
          existing.prev_excerpt = None;
        }
      } else {
        if locked.store.scheduled_tasks.len() >= 200 {
          return Err("定时任务数量已达上限（200 条）".to_string());
        }
        task.created_at_ms = if task.created_at_ms == 0 { now_ms() } else { task.created_at_ms };
        locked.store.scheduled_tasks.push(task);
      }
      self.mark_store_dirty();
      locked.notice = Some("已保存定时任务".to_string());
      (
        self.bump_store_disk_revision(),
        Self::snapshot_from_locked(&locked),
      )
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_scheduled_task(
    &self,
    app: &AppHandle,
    task_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let clean_id = task_id.trim();
    if clean_id.is_empty() {
      return Err("无效的定时任务 ID".to_string());
    }
    let (save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let before = locked.store.scheduled_tasks.len();
      locked.store.scheduled_tasks.retain(|t| t.id != clean_id);
      if locked.store.scheduled_tasks.len() == before {
        return Err("未找到对应的定时任务".to_string());
      }
      self.mark_store_dirty();
      locked.notice = Some("已删除定时任务".to_string());
      (
        self.bump_store_disk_revision(),
        Self::snapshot_from_locked(&locked),
      )
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  async fn execute_scheduled_account_prompt_with_mcp(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    prompt: &str,
    mcp_server_ids: &[String],
    mcp_allowed_tools: &[String],
  ) -> Result<String, String> {
    if key.provider_id.is_external() && !mcp_server_ids.is_empty() {
      let ext_opt = {
        let locked = self.inner.lock().await;
        locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == *key)
          .cloned()
      };
      if let Some(ext) = ext_opt {
        if ext.kind == ExternalAgentKind::OpenaiApi {
          let (openai_tools, fn_map) = self
            .collect_mcp_openai_tools_for_ids(mcp_server_ids, mcp_allowed_tools, true)
            .await;
          if !openai_tools.is_empty() {
            let fn_map = Arc::new(fn_map);
            return crate::group_transport::execute_openai_api_turn_with_tools(
              &ext,
              "你是运行在多智能体工作台中的定时巡检助手，请用简洁清晰的结果直接答复任务指令。仅可使用提供的只读 MCP 工具查询实时信息。",
              prompt,
              &openai_tools,
              |_| {},
              move |fn_name, args_val| {
                let fn_map = Arc::clone(&fn_map);
                async move {
                  let Some((server, tool)) = fn_map.get(&fn_name).cloned() else {
                    return Err(format!("未找到已授权的只读 MCP 工具：{fn_name}"));
                  };
                  if tool.is_write_like {
                    return Err("定时任务禁止自动执行写入/敏感类 MCP 工具".to_string());
                  }
                  crate::mcp_client::call_tool_on_server(&server, &tool.name, args_val)
                    .await
                    .map(|r| r.content)
                }
              },
            )
            .await;
          }
        }
      }
    }
    self
      .execute_scheduled_account_prompt(app, key, prompt)
      .await
  }

  async fn execute_scheduled_account_prompt(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    prompt: &str,
  ) -> Result<String, String> {
    if key.provider_id.is_external() {
      let ext = {
        let locked = self.inner.lock().await;
        locked
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == *key)
          .cloned()
          .ok_or_else(|| "未找到对应的 API / CLI 成员".to_string())?
      };
      return match ext.kind {
        ExternalAgentKind::OpenaiApi => {
          crate::group_transport::execute_openai_api_turn(
            &ext,
            "你是运行在多智能体工作台中的定时巡检助手，请用简洁清晰的结果直接答复任务指令。",
            prompt,
            |_| {},
          )
          .await
        }
        ExternalAgentKind::LocalCli => {
          #[cfg(desktop)]
          {
            crate::group_transport::execute_local_cli_turn(&ext, prompt, |_| {}).await
          }
          #[cfg(not(desktop))]
          {
            Err("移动端暂不支持执行本地 CLI 定时任务".to_string())
          }
        }
      };
    }

    if !is_supported_scheduled_ai_provider(&key.provider_id) {
      return Err("该自定义网站仅支持网页浏览，暂不支持后台定时执行".to_string());
    }

    let (proxy_url, timezone, dot_profile_dir) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的执行账号".to_string())?
        .clone();
      if acc.auth_state != AuthState::Authenticated {
        return Err("执行账号登录已失效".to_string());
      }
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, &acc)?;
      let timezone = acc.timezone.clone().or_else(|| {
        acc.proxy_pool_id.as_deref().and_then(|pid| {
          locked
            .store
            .proxy_pools
            .iter()
            .find(|p| p.id == pid)
            .and_then(|p| p.timezone.clone())
        })
      });
      (
        proxy_url,
        timezone,
        locked.app_data_dir.join("profiles").join(&key.uuid),
      )
    };

    let cookie_header = self
      .read_protocol_cookie_header_for_key(app, key)
      .await
      .unwrap_or_default();
    let has_dot_auth = key.provider_id.is_dot()
      && (crate::protocol_dot::has_oauth_credentials(&dot_profile_dir)
        || crate::protocol_dot::has_dot_auth_cookie(&cookie_header));
    let missing_auth = if key.provider_id.is_dot() {
      !has_dot_auth
    } else {
      cookie_header.trim().is_empty()
        || (key.provider_id.is_cue()
          && crate::protocol_cue::extract_cue_token(&cookie_header).is_none())
        || (key.provider_id.is_xiaodou()
          && crate::protocol_xiaodou::extract_xiaodou_session(&cookie_header).is_none())
    };
    if missing_auth {
      return Err("未读取到有效登录凭据，请先重新登录或用 Chrome 伴侣一键导入".to_string());
    }

    let outcome = if key.provider_id.is_hark() {
      crate::protocol_hark::send_and_poll_reply(
        proxy_url.as_ref(),
        &cookie_header,
        timezone.as_deref(),
        prompt,
        &[],
        None,
        None,
      )
      .await
    } else if key.provider_id.is_muse() {
      self
        .send_muse_protocol_with_tracking(
          app,
          key,
          proxy_url.as_ref(),
          &cookie_header,
          prompt,
          &[],
          None,
        )
        .await
    } else if key.provider_id.is_xiaodou() {
      crate::protocol_xiaodou::send_and_stream_reply(
        proxy_url.as_ref(),
        &cookie_header,
        prompt,
        false,
        None,
      )
      .await
    } else if key.provider_id.is_dot() {
      crate::protocol_dot::send_and_stream_reply_with_profile(
        &dot_profile_dir,
        proxy_url.as_ref(),
        &cookie_header,
        prompt,
        None,
        None,
      )
      .await
    } else {
      match crate::protocol_cue::send_and_stream_reply_with_meta(
        proxy_url.as_ref(),
        &cookie_header,
        timezone.as_deref(),
        prompt,
        None,
        None,
        None,
      )
      .await
      {
        crate::protocol_client::ProtocolOutcome::Ok(res) => {
          crate::protocol_client::ProtocolOutcome::Ok(res.reply)
        }
        crate::protocol_client::ProtocolOutcome::NeedsAuth(m) => {
          crate::protocol_client::ProtocolOutcome::NeedsAuth(m)
        }
        crate::protocol_client::ProtocolOutcome::FallbackWebView(m) => {
          crate::protocol_client::ProtocolOutcome::FallbackWebView(m)
        }
        crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        } => crate::protocol_client::ProtocolOutcome::NeedsApproval {
          partial_text,
          thread_url,
          approval,
        },
      }
    };

    match outcome {
      crate::protocol_client::ProtocolOutcome::Ok(reply) => Ok(reply.text),
      crate::protocol_client::ProtocolOutcome::NeedsAuth(msg)
      | crate::protocol_client::ProtocolOutcome::FallbackWebView(msg) => Err(msg),
      crate::protocol_client::ProtocolOutcome::NeedsApproval { partial_text, .. } => {
        if partial_text.trim().is_empty() {
          Err("任务触发了敏感操作审批，请进入对话界面手动确认".to_string())
        } else {
          Ok(partial_text)
        }
      }
    }
  }

  pub(crate) fn should_execute_queued_auto_task(
    task: &ScheduledTaskRecord,
    expected_last_run: Option<u64>,
    now_ms: u64,
  ) -> bool {
    task.enabled
      && task.last_run_at_ms == expected_last_run
      && is_scheduled_task_due_with_clock(task, now_ms, current_local_clock)
  }

  pub async fn run_scheduled_task_now(
    self: &Arc<Self>,
    app: &AppHandle,
    task_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    self.run_scheduled_task_internal(app, task_id, None).await
  }

  async fn run_scheduled_task_internal(
    self: &Arc<Self>,
    app: &AppHandle,
    task_id: &str,
    auto_expected_last_run: Option<Option<u64>>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_id = task_id.trim().to_string();
    let Some(_task_run_guard) = ScheduledTaskRunGuard::try_acquire(&clean_id) else {
      return Err("该定时任务正在执行中，请勿重复触发".to_string());
    };
    let (task, allow_failover, low_threshold) = {
      let locked = self.inner.lock().await;
      let t = locked
        .store
        .scheduled_tasks
        .iter()
        .find(|t| t.id == clean_id)
        .cloned()
        .ok_or_else(|| "未找到对应的定时任务".to_string())?;
      if let Some(expected_last_run) = auto_expected_last_run {
        if !Self::should_execute_queued_auto_task(&t, expected_last_run, now_ms()) {
          return Ok(Self::snapshot_from_locked(&locked));
        }
      }
      let allow = t.auto_failover_on_limit && locked.store.settings.auto_failover_enabled;
      let thresh = locked.store.settings.low_quota_alert_threshold_pct;
      (t, allow, thresh)
    };

    if let Some(raw_monitor_url) = task
      .monitor_url
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string)
    {
      return self.run_webpage_monitor_task(app, task, &raw_monitor_url).await;
    }

    let primary_key = AccountKey {
      provider_id: task.provider_id.clone(),
      uuid: task.account_uuid.clone(),
    };

    let mut chosen_key = primary_key.clone();
    let mut used_failover = false;

    if allow_failover && !primary_key.provider_id.is_external() {
      let primary_limited = {
        let locked = self.inner.lock().await;
        locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == primary_key.provider_id && a.uuid == primary_key.uuid)
          .is_some_and(|acc| {
            acc.auth_state != AuthState::Authenticated
              || evaluate_account_quota(acc).depleted
          })
      };
      if primary_limited {
        let alt = {
          let locked = self.inner.lock().await;
          find_best_failover_account_locked(
            &locked,
            &primary_key.provider_id,
            &primary_key.uuid,
            low_threshold,
          )
        };
        if let Some(alt_k) = alt {
          chosen_key = alt_k;
          used_failover = true;
        }
      }
    }

    let started = std::time::Instant::now();
    let mut run_res = self
      .execute_scheduled_account_prompt_with_mcp(
        app,
        &chosen_key,
        &task.prompt,
        &task.mcp_server_ids,
        &task.mcp_allowed_tools,
      )
      .await;
    self
      .record_usage_sample(
        app,
        &chosen_key,
        started.elapsed().as_millis() as u64,
        run_res.is_ok(),
        "schedule",
      )
      .await;

    if run_res.is_err() && allow_failover && !used_failover && !primary_key.provider_id.is_external() {
      let alt = {
        let locked = self.inner.lock().await;
        find_best_failover_account_locked(
          &locked,
          &primary_key.provider_id,
          &primary_key.uuid,
          low_threshold,
        )
      };
      if let Some(alt_k) = alt {
        chosen_key = alt_k;
        used_failover = true;
        let retry_started = std::time::Instant::now();
        run_res = self
          .execute_scheduled_account_prompt_with_mcp(
            app,
            &chosen_key,
            &task.prompt,
            &task.mcp_server_ids,
            &task.mcp_allowed_tools,
          )
          .await;
        self
          .record_usage_sample(
            app,
            &chosen_key,
            retry_started.elapsed().as_millis() as u64,
            run_res.is_ok(),
            "schedule",
          )
          .await;
      }
    }

    let (status_str, summary_str) = match &run_res {
      Ok(txt) => {
        let st = if used_failover { "failover_ok" } else { "ok" };
        let clean = txt.trim().replace('\n', " ");
        let short: String = clean.chars().take(160).collect();
        (st.to_string(), if short.is_empty() { "已完成".to_string() } else { short })
      }
      Err(err) => {
        let short: String = err.trim().chars().take(160).collect();
        ("error".to_string(), short)
      }
    };

    let notify_body = summary_str.clone();
    let notify_title = match status_str.as_str() {
      "failover_ok" => format!("定时任务「{}」已完成（已自动切备用号）", task.title),
      "ok" => format!("定时任务「{}」已完成", task.title),
      _ => format!("定时任务「{}」执行失败", task.title),
    };

    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(target) = locked
        .store
        .scheduled_tasks
        .iter_mut()
        .find(|t| t.id == clean_id)
      {
        target.last_run_at_ms = Some(now_ms());
        target.last_status = Some(status_str.clone());
        target.last_summary = Some(summary_str);
      }
      self.schedule_debounced_store_save();
      self.mark_store_dirty();
      locked.notice = Some(notify_title.clone());
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);

    if task.notify_on_finish {
      self
        .notify_ai_reply(
          app,
          "schedule",
          notify_title,
          notify_body,
          Some(chosen_key.provider_id.as_str().to_string()),
          Some(chosen_key.uuid),
          None,
        )
        .await;
    }

    run_res.map(|_| snap)
  }

  async fn run_webpage_monitor_task(
    self: &Arc<Self>,
    app: &AppHandle,
    task: ScheduledTaskRecord,
    raw_url: &str,
  ) -> Result<ManagerSnapshot, String> {
    let normalized = crate::builtin_browser::normalize_browser_url(raw_url)?;
    #[cfg(desktop)]
    let matching_tab_label: Option<String> = {
      let target_parsed = Url::parse(&normalized).ok();
      let locked = self.inner.lock().await;
      locked
        .builtin_browser_tabs
        .iter()
        .find(|tab| {
          if let (Some(tp), Ok(cp)) = (target_parsed.as_ref(), Url::parse(&tab.url)) {
            tp.host_str().map(|h| h.to_ascii_lowercase())
              == cp.host_str().map(|h| h.to_ascii_lowercase())
              && tp.path().trim_end_matches('/') == cp.path().trim_end_matches('/')
          } else {
            tab.url == normalized
          }
        })
        .map(|t| t.label.clone())
    };
    #[cfg(not(desktop))]
    let matching_tab_label: Option<String> = None;

    #[cfg(desktop)]
    let fetched_text: Option<String> = if let Some(ref lbl) = matching_tab_label {
      let mut captured = None;
      if let Some(wv) = app.get_webview(lbl) {
        if let Ok(page) = crate::builtin_browser::capture_builtin_browser_snapshot(&wv).await {
          if !page.text.trim().is_empty() {
            captured = Some(page.text);
          }
        }
      }
      captured
    } else {
      None
    };
    #[cfg(not(desktop))]
    let fetched_text: Option<String> = {
      let _ = matching_tab_label;
      None
    };

    let fetch_res: Result<String, String> = if let Some(txt) = fetched_text {
      Ok(txt)
    } else {
      #[cfg(desktop)]
      let proxy_opt = {
        let locked = self.inner.lock().await;
        let active_k = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        Self::resolve_builtin_browser_proxy_locked(&locked.store, active_k.as_ref())?
      };
      #[cfg(not(desktop))]
      let proxy_opt: Option<Url> = None;

      match crate::protocol_client::build_protocol_http_client(proxy_opt.as_ref(), 20) {
        Err(err) => Err(format!("构建请求失败：{err}")),
        Ok(client) => match client
          .get(&normalized)
          .timeout(std::time::Duration::from_secs(20))
          .send()
          .await
        {
          Err(err) => Err(format!("抓取网页失败：{err}")),
          Ok(resp) => {
            let status = resp.status();
            match resp.text().await {
              Err(err) => Err(format!("读取网页响应失败：{err}")),
              Ok(body) => {
                if !status.is_success() {
                  Err(format!("网页返回状态码 {}", status.as_u16()))
                } else {
                  Ok(crate::builtin_browser::strip_html_to_text(&body))
                }
              }
            }
          }
        },
      }
    };

    let (mut status_str, mut summary_str, new_hash_opt, new_excerpt_opt, changed, im_cfgs_opt, judge_body_opt) = match &fetch_res {
      Err(err) => {
        let short: String = err.chars().take(160).collect();
        ("error".to_string(), short, None, None, false, None, None)
      }
      Ok(visible_text) => {
        let clean_text = visible_text.trim();
        let hash = crate::builtin_browser::fnv1a_hash_hex(clean_text);
        let excerpt: String = clean_text.chars().take(180).collect();
        let judge_body: String = clean_text.chars().take(1400).collect();
        match task.last_content_hash.as_deref() {
          None => {
            let msg = if excerpt.is_empty() {
              "已建立基线（页面正文为空）".to_string()
            } else {
              format!(
                "已建立基线 · {}",
                excerpt.chars().take(70).collect::<String>()
              )
            };
            ("ok".to_string(), msg, Some(hash), Some(excerpt), false, None, None)
          }
          Some(old_hash) if old_hash == hash => (
            "ok".to_string(),
            format!(
              "内容无变化 · {}",
              excerpt.chars().take(70).collect::<String>()
            ),
            Some(hash),
            Some(excerpt),
            false,
            None,
            None,
          ),
          Some(_) => {
            let im_cfgs = if task.notify_im_channels {
              let locked = self.inner.lock().await;
              Some(locked.store.settings.im_channels.clone())
            } else {
              None
            };
            (
              "changed".to_string(),
              format!(
                "检测到更新：{}",
                excerpt.chars().take(100).collect::<String>()
              ),
              Some(hash),
              Some(excerpt),
              true,
              im_cfgs,
              Some(judge_body),
            )
          }
        }
      }
    };

    let mut should_alert = changed;
    let mut ai_match_note: Option<String> = None;
    if changed {
      if let Some(cond) = task
        .monitor_condition
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        let ai_key_opt = {
          let locked = self.inner.lock().await;
          if !task.account_uuid.is_empty() && task.account_uuid != "builtin_monitor" {
            Some(AccountKey {
              provider_id: task.provider_id.clone(),
              uuid: task.account_uuid.clone(),
            })
          } else {
            locked
              .store
              .accounts
              .iter()
              .find(|a| {
                a.auth_state == AuthState::Authenticated
                  && is_supported_scheduled_ai_provider(&a.provider_id)
              })
              .map(|a| AccountKey {
                provider_id: a.provider_id.clone(),
                uuid: a.uuid.clone(),
              })
          }
        };
        if let Some(ai_key) = ai_key_opt {
          let prev_text: String = task
            .last_excerpt
            .as_deref()
            .unwrap_or("")
            .chars()
            .take(900)
            .collect();
          let new_text = judge_body_opt.as_deref().unwrap_or("");
          let judge_prompt = format!(
            "你是网页变动语义过滤助手。请判断下面网页更新是否满足用户的提醒条件。\n\n提醒条件：{cond}\n网页标题：{}\n网页链接：{normalized}\n\n上次摘要：\n{prev_text}\n\n本次最新正文：\n{new_text}\n\n严格规则：第一行必须以 MATCH（满足条件，需要提醒）或 IGNORE（未满足条件，无需打扰）开头，紧接一句简洁中文原因说明。",
            task.title
          );
          if let Ok(Ok(ai_reply)) = tokio::time::timeout(
            std::time::Duration::from_secs(25),
            self.execute_scheduled_account_prompt(app, &ai_key, &judge_prompt),
          )
          .await
          {
            let (matched, reason) = parse_monitor_ai_verdict(&ai_reply);
            if matched {
              if !reason.is_empty() {
                ai_match_note = Some(format!("AI 判定命中：{reason}"));
                summary_str = format!("AI 命中：{reason}").chars().take(160).collect();
              }
            } else {
              should_alert = false;
              status_str = "filtered".to_string();
              summary_str = format!(
                "AI 已过滤（未满足条件）：{}",
                if reason.is_empty() { "变化未达到提醒门槛" } else { &reason }
              )
              .chars()
              .take(160)
              .collect();
            }
          }
        }
      }
    }

    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(target) = locked
        .store
        .scheduled_tasks
        .iter_mut()
        .find(|t| t.id == task.id)
      {
        target.last_run_at_ms = Some(now_ms());
        target.last_status = Some(status_str.clone());
        target.last_summary = Some(summary_str.clone());
        if let Some(h) = new_hash_opt {
          target.last_content_hash = Some(h);
        }
        if let Some(ex) = new_excerpt_opt.clone() {
          if changed {
            target.prev_excerpt = target.last_excerpt.clone();
          }
          target.last_excerpt = Some(ex);
        }
      }
      self.schedule_debounced_store_save();
      self.mark_store_dirty();
      if should_alert {
        locked.notice = Some(format!("网页巡检发现更新「{}」", task.title));
      } else if status_str == "filtered" {
        locked.notice = Some(format!("网页巡检变化已被 AI 过滤「{}」", task.title));
      } else if status_str == "error" {
        locked.notice = Some(format!("网页巡检失败「{}」", task.title));
      }
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);

    if should_alert {
      let excerpt_show = new_excerpt_opt.unwrap_or_default();
      let body_with_ai = if let Some(ref note) = ai_match_note {
        format!("{note}\n{normalized}\n{excerpt_show}")
      } else {
        format!("{normalized}\n{excerpt_show}")
      };
      if task.notify_on_finish {
        self
          .notify_ai_reply(
            app,
            "monitor",
            format!("网页巡检发现更新「{}」", task.title),
            body_with_ai.clone(),
            None,
            None,
            Some(task.id.clone()),
          )
          .await;
      }
      #[cfg(desktop)]
      if let Some(im_cfgs) = im_cfgs_opt {
        let alert = if let Some(ref note) = ai_match_note {
          format!(
            "【网页更新提醒】{}\n{note}\n链接：{}\n\n摘要：{}",
            task.title, normalized, excerpt_show
          )
        } else {
          format!(
            "【网页更新提醒】{}\n链接：{}\n\n摘要：{}",
            task.title, normalized, excerpt_show
          )
        };
        self.im_channels.broadcast_alert(&im_cfgs, &alert).await;
      }
      #[cfg(not(desktop))]
      let _ = im_cfgs_opt;
    } else if status_str == "error" && task.notify_on_finish {
      self
        .notify_ai_reply(
          app,
          "monitor",
          format!("网页巡检失败「{}」", task.title),
          summary_str.clone(),
          None,
          None,
          Some(task.id.clone()),
        )
        .await;
    }

    fetch_res.map(|_| snap)
  }

  pub(super) async fn run_due_scheduled_tasks_tick(self: &Arc<Self>, app: &AppHandle) {
    let Some(busy_guard) = ScheduleTickBusyGuard::try_acquire() else {
      return;
    };
    let has_enabled_tasks = {
      let locked = self.inner.lock().await;
      locked.store.scheduled_tasks.iter().any(|t| t.enabled)
    };
    if !has_enabled_tasks {
      return;
    }
    let now = now_ms();
    let due_tasks: Vec<(String, Option<u64>)> = {
      let locked = self.inner.lock().await;
      locked
        .store
        .scheduled_tasks
        .iter()
        .filter(|t| {
          !ScheduledTaskRunGuard::is_running(&t.id)
            && is_scheduled_task_due_with_clock(t, now, current_local_clock)
        })
        .map(|t| (t.id.clone(), t.last_run_at_ms))
        .collect()
    };

    if due_tasks.is_empty() {
      return;
    }

    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let _busy_guard = busy_guard;
      for (id, expected_last_run) in due_tasks {
        let _ = mgr
          .run_scheduled_task_internal(&app_h, &id, Some(expected_last_run))
          .await;
      }
    });
  }
}

fn is_supported_scheduled_ai_provider(pid: &ProviderId) -> bool {
  pid.is_hark() || pid.is_muse() || pid.is_cue() || pid.is_xiaodou() || pid.is_dot()
}

struct ScheduleTickBusyGuard;

impl ScheduleTickBusyGuard {
  fn try_acquire() -> Option<Self> {
    SCHEDULE_TICK_BUSY
      .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
      .ok()
      .map(|_| Self)
  }
}

impl Drop for ScheduleTickBusyGuard {
  fn drop(&mut self) {
    SCHEDULE_TICK_BUSY.store(false, Ordering::SeqCst);
  }
}

fn parse_monitor_ai_verdict(reply: &str) -> (bool, String) {
  let trimmed = reply.trim();
  if trimmed.is_empty() {
    return (true, String::new());
  }
  let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
  let upper = first_line.to_ascii_uppercase();
  if upper.starts_with("IGNORE")
    || upper.starts_with("NO_MATCH")
    || upper.starts_with("FALSE")
    || first_line.starts_with("跳过")
    || first_line.starts_with("忽略")
  {
    let rest = first_line
      .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '_' || c == ':' || c == '：' || c == ' ')
      .trim_start_matches("跳过")
      .trim_start_matches("忽略")
      .trim_start_matches([':', '：', '-', '—', ' '])
      .trim();
    let tail = if rest.is_empty() {
      trimmed.lines().skip(1).collect::<Vec<_>>().join(" ").trim().to_string()
    } else {
      rest.to_string()
    };
    return (false, tail.chars().take(140).collect());
  }
  if upper.starts_with("MATCH")
    || upper.starts_with("TRIGGER")
    || upper.starts_with("TRUE")
    || first_line.starts_with("命中")
  {
    let rest = first_line
      .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '_' || c == ':' || c == '：' || c == ' ')
      .trim_start_matches("命中")
      .trim_start_matches([':', '：', '-', '—', ' '])
      .trim();
    let tail = if rest.is_empty() {
      trimmed.lines().skip(1).collect::<Vec<_>>().join(" ").trim().to_string()
    } else {
      rest.to_string()
    };
    return (true, tail.chars().take(140).collect());
  }
  (true, trimmed.chars().take(140).collect())
}

#[cfg(test)]
mod scheduler_tests {
  use super::*;

  fn make_task(schedule: ScheduledTaskSchedule) -> ScheduledTaskRecord {
    ScheduledTaskRecord {
      id: "t1".to_string(),
      title: "每日巡检".to_string(),
      provider_id: ProviderId::muse(),
      account_uuid: "00000000-0000-4000-8000-000000000001".to_string(),
      prompt: "总结今天热点".to_string(),
      schedule,
      enabled: true,
      auto_failover_on_limit: true,
      notify_on_finish: true,
      last_run_at_ms: None,
      last_status: None,
      last_summary: None,
      monitor_url: None,
      monitor_condition: None,
      last_content_hash: None,
      last_excerpt: None,
      prev_excerpt: None,
      notify_im_channels: false,
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
      created_at_ms: 1_000,
    }
  }

  #[test]
  fn scheduled_task_monitor_roundtrip_preserves_prev_excerpt() {
    let mut t = make_task(ScheduledTaskSchedule::Interval { every_mins: 30 });
    t.monitor_url = Some("https://example.com/news".to_string());
    t.monitor_condition = Some("仅当出现降价时提醒".to_string());
    t.prev_excerpt = Some("旧版标题 A · 发布时间 10:00".to_string());
    t.last_excerpt = Some("新版标题 B · 发布时间 10:30".to_string());
    t.notify_im_channels = true;
    let json = serde_json::to_string(&t).unwrap();
    let decoded: ScheduledTaskRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.monitor_condition.as_deref(), Some("仅当出现降价时提醒"));
    assert_eq!(decoded.prev_excerpt.as_deref(), Some("旧版标题 A · 发布时间 10:00"));
    assert_eq!(decoded.last_excerpt.as_deref(), Some("新版标题 B · 发布时间 10:30"));
    assert!(decoded.notify_im_channels);
  }

  #[test]
  fn parse_monitor_ai_verdict_handles_match_ignore_and_fallback() {
    assert_eq!(
      parse_monitor_ai_verdict("IGNORE：仅广告Banner更新，未见降价"),
      (false, "仅广告Banner更新，未见降价".to_string())
    );
    assert_eq!(
      parse_monitor_ai_verdict("MATCH - 价格从 3999 降至 2899"),
      (true, "价格从 3999 降至 2899".to_string())
    );
    assert_eq!(
      parse_monitor_ai_verdict("看起来有新版本发布了"),
      (true, "看起来有新版本发布了".to_string())
    );
  }

  #[test]
  fn is_scheduled_task_due_allows_monitor_url_without_prompt() {
    let mut t = make_task(ScheduledTaskSchedule::Interval { every_mins: 5 });
    t.prompt = String::new();
    t.monitor_url = Some("https://example.com/status".to_string());
    assert!(is_scheduled_task_due(&t, 10_000_000, 10, 0, 20261210));
    t.last_run_at_ms = Some(10_000_000);
    assert!(!is_scheduled_task_due(&t, 10_000_000 + 2 * 60_000, 10, 2, 20261210));
    assert!(is_scheduled_task_due(&t, 10_000_000 + 5 * 60_000, 10, 5, 20261210));
  }

  #[test]
  fn daily_task_fires_once_per_day_after_target_time() {
    let mut t = make_task(ScheduledTaskSchedule::Daily { hour: 9, minute: 30 });
    assert!(!is_scheduled_task_due(&t, 1_700_000_000_000, 9, 29, 20261210));
    assert!(is_scheduled_task_due(&t, 1_700_000_000_000, 9, 30, 20261210));
    t.last_run_at_ms = Some(1_700_000_000_000);
    assert!(!is_scheduled_task_due(&t, 1_700_000_060_000, 9, 31, 20261210));
    assert!(is_scheduled_task_due(&t, 1_700_000_000_000 + 86_400_000, 9, 30, 20261211));
  }

  #[test]
  fn interval_task_respects_cooldown() {
    let mut t = make_task(ScheduledTaskSchedule::Interval { every_mins: 15 });
    assert!(is_scheduled_task_due(&t, 10_000_000, 10, 0, 20261210));
    t.last_run_at_ms = Some(10_000_000);
    assert!(!is_scheduled_task_due(&t, 10_000_000 + 14 * 60_000, 10, 14, 20261210));
    assert!(is_scheduled_task_due(&t, 10_000_000 + 15 * 60_000, 10, 15, 20261210));
  }

  #[test]
  fn metrics_aggregation_computes_7d_totals_and_ranking() {
    let acc1 = AccountRecord {
      provider_id: ProviderId::muse(),
      uuid: "u1".to_string(),
      alias: "FastOne".to_string(),
      remark: None,
      account_email: None,
      account_email_manual: false,
      agent_name: None,
      created_at_ms: 1,
      auto_alias: false,
      proxy_url: None,
      proxy_via_relay: false,
      proxy_pool_id: None,
      proxy_pool_node_id: None,
      proxy_session_nonce: None,
      timezone: None,
      avatar_url: None,
      quota_text: None,
      quota_percent: Some(90),
      quota_detail: None,
      auth_state: AuthState::Authenticated,
      auth_updated_at_ms: 1,
      cookie_expires_at_ms: None,
      cookie_session_only: false,
      cue_agents: Vec::new(),
      active_cue_agent_uid: None,
      lightweight_chat: false,
      keep_ready: false,
      keep_ready_updated_at_ms: None,
    };
    let now = 2_000_000_000_000u64;
    let samples = vec![
      AccountUsageSample {
        provider_id: ProviderId::muse(),
        account_uuid: "u1".to_string(),
        timestamp_ms: now - 10_000,
        latency_ms: 1200,
        ok: true,
        source: "direct".to_string(),
      },
      AccountUsageSample {
        provider_id: ProviderId::muse(),
        account_uuid: "u1".to_string(),
        timestamp_ms: now - 5_000,
        latency_ms: 800,
        ok: false,
        source: "group".to_string(),
      },
      AccountUsageSample {
        provider_id: ProviderId::muse(),
        account_uuid: "u1".to_string(),
        timestamp_ms: now - 9 * 86_400_000,
        latency_ms: 500,
        ok: true,
        source: "direct".to_string(),
      },
    ];
    let summary = aggregate_usage_metrics(&[acc1], &[], &samples, now, 7);
    assert_eq!(summary.total_calls, 2);
    assert_eq!(summary.total_success, 1);
    assert_eq!(summary.avg_latency_ms, 1000);
    assert_eq!(summary.rows.len(), 1);
    assert_eq!(summary.rows[0].alias, "FastOne");
    assert_eq!(summary.rows[0].max_latency_ms, 1200);
  }

  #[test]
  fn current_local_clock_returns_valid_date_and_time() {
    let (day_key, hour, minute) = current_local_clock(1_700_000_000_000);
    assert!(day_key >= 20231114);
    assert!(hour <= 23);
    assert!(minute <= 59);
  }

  #[test]
  fn daily_task_does_not_repeat_on_dst_fallback_day() {
    let mut t = make_task(ScheduledTaskSchedule::Daily { hour: 0, minute: 0 });
    // Simulated New York DST fallback:
    // t0 = 00:00 EDT (day 20261101)
    // t1 = 02:00 EST (still day 20261101, 3 real hours = 10_800_000 ms later!)
    // t2 = 00:00 EST next day (20261102)
    let t0 = 1_793_505_600_000u64;
    let t1 = t0 + 3 * 3_600_000;
    let t2 = t0 + 25 * 3_600_000;
    let ny_dst_clock = move |ts_ms: u64| -> (i64, u8, u8) {
      if ts_ms == t0 {
        (20261101, 0, 0)
      } else if ts_ms == t1 {
        (20261101, 2, 0)
      } else {
        (20261102, 0, 0)
      }
    };
    assert!(is_scheduled_task_due_with_clock(&t, t0, ny_dst_clock));
    t.last_run_at_ms = Some(t0);
    assert!(!is_scheduled_task_due_with_clock(&t, t1, ny_dst_clock));
    assert!(is_scheduled_task_due_with_clock(&t, t2, ny_dst_clock));
  }

  #[test]
  fn scheduled_task_run_guard_prevents_concurrent_same_task_execution() {
    let g1 = ScheduledTaskRunGuard::try_acquire("task-lock-test").expect("first acquire");
    assert!(ScheduledTaskRunGuard::is_running("task-lock-test"));
    assert!(ScheduledTaskRunGuard::try_acquire("task-lock-test").is_none());
    drop(g1);
    assert!(!ScheduledTaskRunGuard::is_running("task-lock-test"));
    assert!(ScheduledTaskRunGuard::try_acquire("task-lock-test").is_some());
  }

  #[test]
  fn queued_auto_task_skips_when_already_ran_or_disabled() {
    let mut t = make_task(ScheduledTaskSchedule::Interval { every_mins: 60 });
    t.last_run_at_ms = Some(1_000_000);
    let now = 1_000_000 + 61 * 60_000;
    assert!(SessionManager::should_execute_queued_auto_task(&t, Some(1_000_000), now));

    // Simulates manual run finishing while the auto task was queued.
    t.last_run_at_ms = Some(now - 5_000);
    assert!(!SessionManager::should_execute_queued_auto_task(&t, Some(1_000_000), now));

    // Simulates user disabling the task before lock acquisition.
    t.last_run_at_ms = Some(1_000_000);
    t.enabled = false;
    assert!(!SessionManager::should_execute_queued_auto_task(&t, Some(1_000_000), now));
  }

  #[test]
  fn monitor_ai_provider_filter_excludes_custom_and_momo() {
    assert!(is_supported_scheduled_ai_provider(&ProviderId::hark()));
    assert!(is_supported_scheduled_ai_provider(&ProviderId::muse()));
    assert!(is_supported_scheduled_ai_provider(&ProviderId::cue()));
    assert!(is_supported_scheduled_ai_provider(&ProviderId::xiaodou()));
    assert!(is_supported_scheduled_ai_provider(&ProviderId::dot()));
    assert!(!is_supported_scheduled_ai_provider(&ProviderId::momo()));
    assert!(!is_supported_scheduled_ai_provider(
      &ProviderId::parse("custom-site1").unwrap()
    ));
  }

  #[test]
  fn schedule_tick_busy_guard_releases_on_drop_and_unwind() {
    let res = std::panic::catch_unwind(|| {
      let _guard = ScheduleTickBusyGuard::try_acquire().expect("acquire busy guard");
      assert!(SCHEDULE_TICK_BUSY.load(Ordering::SeqCst));
      assert!(ScheduleTickBusyGuard::try_acquire().is_none());
      panic!("simulated tick panic");
    });
    assert!(res.is_err());
    assert!(!SCHEDULE_TICK_BUSY.load(Ordering::SeqCst));
    let reacquired = ScheduleTickBusyGuard::try_acquire();
    assert!(reacquired.is_some());
  }
}
