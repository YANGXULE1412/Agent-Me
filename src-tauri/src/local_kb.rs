#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BM25_K1: f64 = 1.5;
pub const DEFAULT_BM25_B: f64 = 0.75;
pub const DEFAULT_CHUNK_MAX_CHARS: usize = 600;
pub const DEFAULT_CHUNK_OVERLAP_CHARS: usize = 100;
pub const MAX_KB_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChunkConfig {
    pub max_chars: usize,
    pub overlap_chars: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            max_chars: DEFAULT_CHUNK_MAX_CHARS,
            overlap_chars: DEFAULT_CHUNK_OVERLAP_CHARS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KbDocumentInput {
    pub id: String,
    pub title: String,
    pub source: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbChunk {
    pub id: String,
    pub doc_id: String,
    pub title: String,
    pub source: String,
    pub chunk_index: usize,
    pub content: String,
    pub char_len: usize,
    pub token_len: usize,
    pub term_freqs: HashMap<String, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KbSearchHit {
    pub doc_id: String,
    pub title: String,
    pub source: String,
    pub chunk_index: usize,
    pub snippet: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalKbIndex {
    chunks: Vec<KbChunk>,
    doc_freq: HashMap<String, usize>,
    avg_doc_len: f64,
    pub k1: f64,
    pub b: f64,
}

impl Default for LocalKbIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalKbIndex {
    pub fn new() -> Self {
        Self::with_params(DEFAULT_BM25_K1, DEFAULT_BM25_B)
    }

    pub fn with_params(k1: f64, b: f64) -> Self {
        Self {
            chunks: Vec::new(),
            doc_freq: HashMap::new(),
            avg_doc_len: 0.0,
            k1: k1.max(0.0),
            b: b.clamp(0.0, 1.0),
        }
    }

    pub fn from_documents(docs: &[KbDocumentInput], cfg: ChunkConfig) -> Self {
        let mut index = Self::new();
        for doc in docs {
            index.push_document_chunks(doc, cfg);
        }
        index.rebuild_stats();
        index
    }

    pub fn load_text_files(paths: &[PathBuf], cfg: ChunkConfig) -> Result<Self, String> {
        let mut docs = Vec::new();
        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "md" | "markdown" | "txt") {
                continue;
            }
            let meta = fs::metadata(path)
                .map_err(|err| format!("读取文件信息失败 ({}): {err}", path.display()))?;
            if !meta.is_file() {
                continue;
            }
            if meta.len() > MAX_KB_FILE_BYTES {
                return Err(format!(
                    "知识库文件超过 {} MB 上限 ({})",
                    MAX_KB_FILE_BYTES / (1024 * 1024),
                    path.display()
                ));
            }
            let content = fs::read_to_string(path)
                .map_err(|err| format!("读取知识库文件失败 ({}): {err}", path.display()))?;
            if content.trim().is_empty() {
                continue;
            }
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
                .to_string();
            let source = path.to_string_lossy().to_string();
            docs.push(KbDocumentInput {
                id: source.clone(),
                title,
                source,
                content,
            });
        }
        Ok(Self::from_documents(&docs, cfg))
    }

    pub fn add_document(&mut self, doc: &KbDocumentInput, cfg: ChunkConfig) {
        self.chunks.retain(|c| c.doc_id != doc.id);
        self.push_document_chunks(doc, cfg);
        self.rebuild_stats();
    }

    pub fn remove_document(&mut self, doc_id: &str) -> bool {
        let before = self.chunks.len();
        self.chunks.retain(|c| c.doc_id != doc_id);
        let removed = self.chunks.len() != before;
        if removed {
            self.rebuild_stats();
        }
        removed
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn chunks(&self) -> &[KbChunk] {
        &self.chunks
    }

    fn push_document_chunks(&mut self, doc: &KbDocumentInput, cfg: ChunkConfig) {
        let pieces = chunk_text(&doc.content, cfg);
        let title_tokens = tokenize(&doc.title);
        for (chunk_index, content) in pieces.into_iter().enumerate() {
            let mut term_freqs: HashMap<String, u32> = HashMap::new();
            let body_tokens = tokenize(&content);
            // Boost title terms mildly (weight 2) so title-relevant chunks surface naturally.
            for tok in &title_tokens {
                *term_freqs.entry(tok.clone()).or_insert(0) += 2;
            }
            for tok in &body_tokens {
                *term_freqs.entry(tok.clone()).or_insert(0) += 1;
            }
            let token_len = body_tokens.len() + title_tokens.len() * 2;
            let char_len = content.chars().count();
            self.chunks.push(KbChunk {
                id: format!("{}#{}", doc.id, chunk_index),
                doc_id: doc.id.clone(),
                title: doc.title.clone(),
                source: doc.source.clone(),
                chunk_index,
                content,
                char_len,
                token_len,
                term_freqs,
            });
        }
    }

    pub fn rebuild_stats(&mut self) {
        self.doc_freq.clear();
        if self.chunks.is_empty() {
            self.avg_doc_len = 0.0;
            return;
        }
        let mut total_len: usize = 0;
        for chunk in &self.chunks {
            total_len += chunk.token_len.max(1);
            for term in chunk.term_freqs.keys() {
                *self.doc_freq.entry(term.clone()).or_insert(0) += 1;
            }
        }
        self.avg_doc_len = (total_len as f64) / (self.chunks.len() as f64);
    }

    /// Searches indexed chunks with Okapi BM25 and enforces both `top_k` and cumulative `max_chars`.
    pub fn search(&self, query: &str, top_k: usize, max_chars: usize) -> Vec<KbSearchHit> {
        if self.chunks.is_empty() || top_k == 0 || max_chars == 0 {
            return Vec::new();
        }
        let query_tokens = tokenize(query);
        if query_tokens.is_empty() {
            return Vec::new();
        }
        let unique_query_terms: Vec<String> = {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for tok in query_tokens {
                if seen.insert(tok.clone()) {
                    out.push(tok);
                }
            }
            out
        };

        let n = self.chunks.len() as f64;
        let avgdl = self.avg_doc_len.max(1.0);
        let mut scored: Vec<(usize, f64)> = Vec::new();

        for (idx, chunk) in self.chunks.iter().enumerate() {
            let dl = chunk.token_len.max(1) as f64;
            let mut score = 0.0;
            for term in &unique_query_terms {
                let Some(&tf_raw) = chunk.term_freqs.get(term) else {
                    continue;
                };
                if tf_raw == 0 {
                    continue;
                }
                let df = *self.doc_freq.get(term).unwrap_or(&0) as f64;
                // Standard non-negative Okapi BM25 IDF variant.
                let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                let tf = tf_raw as f64;
                let denom = tf + self.k1 * (1.0 - self.b + self.b * (dl / avgdl));
                score += idf * (tf * (self.k1 + 1.0)) / denom.max(1e-9);
            }
            if score > 0.0 {
                scored.push((idx, score));
            }
        }

        scored.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| self.chunks[a.0].doc_id.cmp(&self.chunks[b.0].doc_id))
                .then_with(|| self.chunks[a.0].chunk_index.cmp(&self.chunks[b.0].chunk_index))
        });

        let mut results = Vec::new();
        let mut used_chars = 0usize;
        for (idx, score) in scored {
            if results.len() >= top_k {
                break;
            }
            let remaining = max_chars.saturating_sub(used_chars);
            if remaining == 0 {
                break;
            }
            let chunk = &self.chunks[idx];
            let snippet = truncate_chars(&chunk.content, remaining);
            let snippet_len = snippet.chars().count();
            if snippet_len == 0 {
                break;
            }
            used_chars += snippet_len;
            results.push(KbSearchHit {
                doc_id: chunk.doc_id.clone(),
                title: chunk.title.clone(),
                source: chunk.source.clone(),
                chunk_index: chunk.chunk_index,
                snippet,
                score,
            });
        }
        results
    }

    /// Formats BM25 hits cleanly for `@知识库` injection into any AI prompt while strictly
    /// guaranteeing the returned string length does not exceed `max_chars` Unicode characters.
    pub fn build_context_block(&self, query: &str, top_k: usize, max_chars: usize) -> String {
        if max_chars == 0 || top_k == 0 {
            return String::new();
        }
        let hits = self.search(query, top_k, max_chars);
        if hits.is_empty() {
            return String::new();
        }

        let header = "【本地知识库参考片段】\n";
        let header_len = header.chars().count();
        if max_chars <= header_len {
            return truncate_chars(header.trim_end(), max_chars);
        }

        let mut out = String::from(header);
        let mut used = header_len;
        let mut appended = 0usize;

        for (i, hit) in hits.iter().enumerate() {
            let source_part = if hit.source.trim().is_empty() || hit.source == hit.title {
                String::new()
            } else {
                format!("（{}）", hit.source.trim())
            };
            let prefix = if appended > 0 { "\n\n" } else { "" };
            let meta = format!("{prefix}[知识库 #{}] {}{}\n", i + 1, hit.title.trim(), source_part);
            let meta_len = meta.chars().count();
            if used + meta_len >= max_chars {
                break;
            }
            let avail_body = max_chars - used - meta_len;
            let body = truncate_chars(hit.snippet.trim(), avail_body);
            if body.is_empty() {
                break;
            }
            out.push_str(&meta);
            out.push_str(&body);
            used += meta_len + body.chars().count();
            appended += 1;
        }

        if appended == 0 {
            return String::new();
        }
        out
    }
}

pub fn chunk_text(text: &str, cfg: ChunkConfig) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let max_chars = cfg.max_chars.max(32);
    let overlap_chars = cfg.overlap_chars.min(max_chars.saturating_sub(1));

    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= max_chars {
        return vec![trimmed.to_string()];
    }

    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let hard_end = (start + max_chars).min(chars.len());
        let end = if hard_end == chars.len() {
            hard_end
        } else {
            find_natural_break(&chars, start, hard_end)
        };

        let piece: String = chars[start..end].iter().collect();
        let piece_trimmed = piece.trim();
        if !piece_trimmed.is_empty() {
            chunks.push(piece_trimmed.to_string());
        }
        if end >= chars.len() {
            break;
        }
        let next_start = end.saturating_sub(overlap_chars);
        start = if next_start <= start { end } else { next_start };
    }
    chunks
}

fn find_natural_break(chars: &[char], start: usize, hard_end: usize) -> usize {
    let search_floor = start + ((hard_end - start) / 2);
    // Prefer blank-line paragraph break.
    for i in (search_floor + 1..hard_end).rev() {
        if chars[i] == '\n' && chars[i - 1] == '\n' {
            return i + 1;
        }
    }
    // Then single newline or sentence terminator.
    for i in (search_floor..hard_end).rev() {
        if matches!(
            chars[i],
            '\n' | '。' | '！' | '？' | '；' | '.' | '!' | '?' | ';'
        ) {
            return i + 1;
        }
    }
    // Then whitespace.
    for i in (search_floor..hard_end).rev() {
        if chars[i].is_whitespace() {
            return i + 1;
        }
    }
    hard_end
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut iter = text.char_indices();
    if let Some((byte_idx, _)) = iter.nth(max_chars) {
        text[..byte_idx].to_string()
    } else {
        text.to_string()
    }
}

/// Hybrid CJK + Latin tokenizer:
/// - CJK runs emit stopword-filtered unigrams plus all consecutive bigrams.
/// - ASCII/Latin alphanumeric runs are lowercased and stopword-filtered.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cjk_buf: Vec<char> = Vec::new();
    let mut latin_buf = String::new();

    let flush_cjk = |buf: &mut Vec<char>, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        for &ch in buf.iter() {
            if !is_cjk_stopword(ch) {
                out.push(ch.to_string());
            }
        }
        if buf.len() >= 2 {
            for pair in buf.windows(2) {
                let mut bg = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
                bg.push(pair[0]);
                bg.push(pair[1]);
                out.push(bg);
            }
        }
        buf.clear();
    };

    let flush_latin = |buf: &mut String, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let word = std::mem::take(buf).to_ascii_lowercase();
        if word.len() >= 2 && !is_latin_stopword(&word) {
            out.push(word);
        }
    };

    for ch in text.chars() {
        if is_cjk_char(ch) {
            flush_latin(&mut latin_buf, &mut tokens);
            cjk_buf.push(ch);
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            flush_cjk(&mut cjk_buf, &mut tokens);
            latin_buf.push(ch);
        } else {
            flush_cjk(&mut cjk_buf, &mut tokens);
            flush_latin(&mut latin_buf, &mut tokens);
        }
    }
    flush_cjk(&mut cjk_buf, &mut tokens);
    flush_latin(&mut latin_buf, &mut tokens);
    tokens
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

fn is_cjk_stopword(ch: char) -> bool {
    matches!(
        ch,
        '的' | '了' | '在' | '是' | '和' | '与' | '等' | '个' | '中' | '为' | '也' | '就' | '都'
            | '而' | '及' | '着' | '之' | '于' | '将' | '把' | '被' | '从' | '向' | '到' | '对'
            | '以' | '有' | '这' | '那' | '很' | '你' | '我' | '他' | '她' | '它' | '们' | '但'
            | '或' | '并' | '且' | '啊' | '呢' | '吧' | '吗' | '呀'
    )
}

fn is_latin_stopword(word: &str) -> bool {
    matches!(
        word,
        "the" | "and" | "for" | "that" | "with" | "this" | "from" | "are" | "was" | "were"
            | "have" | "has" | "had" | "not" | "but" | "you" | "your" | "can" | "will" | "would"
            | "could" | "should" | "about" | "into" | "over" | "after" | "before" | "when"
            | "where" | "what" | "which" | "who" | "how" | "why" | "is" | "in" | "on" | "at"
            | "to" | "of" | "as" | "by" | "or" | "an" | "be" | "it" | "its" | "they" | "their"
            | "we" | "our" | "do" | "does" | "did"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_docs() -> Vec<KbDocumentInput> {
        vec![
            KbDocumentInput {
                id: "doc-zh".into(),
                title: "本地知识库使用指南".into(),
                source: "notes/kb.md".into(),
                content: "在对话框输入 @知识库 可以触发本地 BM25 检索，支持中文分词与英文混排，无需连接向量数据库。".into(),
            },
            KbDocumentInput {
                id: "doc-en".into(),
                title: "Proxy Failover Architecture".into(),
                source: "docs/proxy.md".into(),
                content: "When an outbound proxy node times out or drops the TLS handshake, the pool router promotes a healthy fallback node automatically.".into(),
            },
            KbDocumentInput {
                id: "doc-mix".into(),
                title: "OpenAI API 配额与限流策略".into(),
                source: "notes/quota.md".into(),
                content: "当 OpenAI API 返回 HTTP 429 或剩余配额低于 10% 时，批量队列会自动冷却当前账号并切换到高配额健康槽位。".into(),
            },
            KbDocumentInput {
                id: "doc-noise".into(),
                title: "周末采购清单".into(),
                source: "notes/todo.txt".into(),
                content: "牛奶、咖啡豆、苹果、鸡蛋、面包、燕麦片。".into(),
            },
        ]
    }

    #[test]
    fn tokenizer_handles_cjk_latin_and_stopwords() {
        let tokens = tokenize("The 本地知识库 with OpenAI_API!");
        assert!(tokens.contains(&"知识".to_string()));
        assert!(tokens.contains(&"识库".to_string()));
        assert!(tokens.contains(&"openai_api".to_string()));
        assert!(!tokens.contains(&"the".to_string()));
        assert!(!tokens.contains(&"with".to_string()));
        assert!(!tokens.contains(&"的".to_string()));
    }

    #[test]
    fn chinese_search_ranks_relevant_doc_first() {
        let idx = LocalKbIndex::from_documents(&sample_docs(), ChunkConfig::default());
        let hits = idx.search("知识库中文检索", 3, 1000);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].doc_id, "doc-zh");
        assert!(hits[0].score > 0.0);
        assert!(hits.iter().all(|h| h.doc_id != "doc-noise"));
    }

    #[test]
    fn english_search_ranks_relevant_doc_first() {
        let idx = LocalKbIndex::from_documents(&sample_docs(), ChunkConfig::default());
        let hits = idx.search("proxy failover fallback node", 3, 1000);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].doc_id, "doc-en");
    }

    #[test]
    fn mixed_cjk_latin_ranking_prefers_exact_overlap() {
        let idx = LocalKbIndex::from_documents(&sample_docs(), ChunkConfig::default());
        let hits = idx.search("OpenAI 配额限流", 3, 1000);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].doc_id, "doc-mix");
        if hits.len() > 1 {
            assert!(hits[0].score >= hits[1].score);
        }
    }

    #[test]
    fn chunking_splits_with_overlap_and_preserves_utf8() {
        let paragraph = "第一段测试内容用于验证分块与重叠逻辑。".repeat(25);
        let cfg = ChunkConfig {
            max_chars: 120,
            overlap_chars: 30,
        };
        let chunks = chunk_text(&paragraph, cfg);
        assert!(chunks.len() > 2);
        for chunk in &chunks {
            assert!(chunk.chars().count() <= 120);
        }
        // Adjacent chunks share overlapping tail/head characters.
        let tail: String = chunks[0]
            .chars()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert!(chunks[1].contains(&tail));
    }

    #[test]
    fn search_and_context_block_enforce_max_chars_budget() {
        let idx = LocalKbIndex::from_documents(&sample_docs(), ChunkConfig::default());
        let hits = idx.search("OpenAI 配额 知识库 proxy", 5, 50);
        let total_chars: usize = hits.iter().map(|h| h.snippet.chars().count()).sum();
        assert!(total_chars <= 50);

        let ctx = idx.build_context_block("OpenAI 配额 知识库 proxy", 5, 110);
        assert!(!ctx.is_empty());
        assert!(ctx.chars().count() <= 110);
        assert!(ctx.contains("本地知识库参考片段"));

        assert_eq!(idx.build_context_block("不存在xyz", 3, 200), "");
        assert_eq!(idx.build_context_block("知识库", 3, 0), "");
    }

    #[test]
    fn add_and_remove_document_updates_stats() {
        let mut idx = LocalKbIndex::from_documents(&sample_docs(), ChunkConfig::default());
        let initial = idx.chunk_count();
        idx.add_document(
            &KbDocumentInput {
                id: "doc-new".into(),
                title: "Rust 异步运行时".into(),
                source: "notes/rust.md".into(),
                content: "tokio 是常用的异步运行时。".into(),
            },
            ChunkConfig::default(),
        );
        assert_eq!(idx.chunk_count(), initial + 1);
        assert_eq!(idx.search("tokio", 1, 200)[0].doc_id, "doc-new");
        assert!(idx.remove_document("doc-new"));
        assert_eq!(idx.chunk_count(), initial);
        assert!(idx.search("tokio", 1, 200).is_empty());
    }
}
