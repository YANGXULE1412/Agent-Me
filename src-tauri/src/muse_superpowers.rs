#![allow(dead_code)]

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_HANDOFF_MAX_STEPS: usize = 8;
pub const DEFAULT_HANDOFF_STEP_MAX_CHARS: usize = 220;
pub const DEFAULT_WORKSPACE_MAX_FILES: usize = 200;
pub const DEFAULT_WORKSPACE_MAX_CHARS: usize = 8_000;
pub const MAX_ARTIFACT_WRITE_BYTES: usize = 2 * 1024 * 1024;
const MAX_LCS_DIFF_LINES: usize = 600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MuseHandoffPack {
    pub goal: String,
    pub completed_steps: Vec<String>,
    pub active_url: Option<String>,
    pub key_artifacts: Vec<String>,
    pub prompt_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileSummary {
    pub rel_path: String,
    pub size_bytes: u64,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceScanSummary {
    pub root_dir: String,
    pub files: Vec<WorkspaceFileSummary>,
    pub skipped_count: usize,
    pub truncated: bool,
    pub summary_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedArtifactFile {
    pub rel_path: String,
    pub language: String,
    pub content: String,
    pub source_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileWriteDiffPreview {
    pub rel_path: String,
    pub exists_before: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub unified_diff: String,
    pub safe_to_write: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MuseGalleryItem {
    pub id: String,
    pub account_uuid: String,
    pub account_label: String,
    /// `"image" | "svg" | "html"`
    pub kind: String,
    pub title: String,
    pub prompt: String,
    pub source_preview: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MuseGallerySourceInput {
    pub id: String,
    pub account_uuid: String,
    pub account_label: String,
    pub prompt_context: String,
    pub content: String,
    #[serde(default)]
    pub media_urls: Vec<String>,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MuseSquadRole {
    pub role_name: String,
    pub instruction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MuseSquadTask {
    pub role_name: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MuseSquadPlan {
    pub goal: String,
    pub tasks: Vec<MuseSquadTask>,
    pub synthesis_prompt: String,
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if let Some((byte_idx, _)) = text.char_indices().nth(max_chars) {
        text[..byte_idx].to_string()
    } else {
        text.to_string()
    }
}

/// Builds a concise continuation handoff prompt for transferring an active Muse task
/// to a backup account without repeating completed work.
pub fn build_muse_handoff_pack(
    goal: &str,
    recent_messages: &[String],
    active_url: Option<&str>,
    artifacts: &[String],
) -> MuseHandoffPack {
    let clean_goal = goal.trim().to_string();
    let completed_steps: Vec<String> = recent_messages
        .iter()
        .map(|m| m.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|m| !m.is_empty())
        .rev()
        .take(DEFAULT_HANDOFF_MAX_STEPS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|m| truncate_chars(&m, DEFAULT_HANDOFF_STEP_MAX_CHARS))
        .collect();

    let clean_url = active_url
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(|u| truncate_chars(u, 300));

    let key_artifacts: Vec<String> = artifacts
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .take(12)
        .map(|a| truncate_chars(a, 180))
        .collect();

    let mut prompt = String::from("【任务无缝接力交接包】\n");
    prompt.push_str("上一个账号已暂停或额度受限，请直接基于以下上下文继续执行，不要重复已完成步骤：\n\n");
    prompt.push_str(&format!(
        "核心目标：{}\n",
        if clean_goal.is_empty() {
            "（未指定）"
        } else {
            &clean_goal
        }
    ));
    if let Some(ref url) = clean_url {
        prompt.push_str(&format!("当前页面：{url}\n"));
    }
    if !completed_steps.is_empty() {
        prompt.push_str("\n已完成进展：\n");
        for (idx, step) in completed_steps.iter().enumerate() {
            prompt.push_str(&format!("{}. {step}\n", idx + 1));
        }
    }
    if !key_artifacts.is_empty() {
        prompt.push_str("\n关键产物/文件：\n");
        for art in &key_artifacts {
            prompt.push_str(&format!("- {art}\n"));
        }
    }
    prompt.push_str("\n请先简短确认当前状态，然后直接推进下一步。");

    MuseHandoffPack {
        goal: clean_goal,
        completed_steps,
        active_url: clean_url,
        key_artifacts,
        prompt_text: prompt,
    }
}

/// Ranks Muse account candidates `(uuid, tag_or_remark, last_active_ms)` for pre-warming,
/// prioritizing `#主力` / `#primary` tagged accounts and most recent activity timestamps.
pub fn select_priority_muse_warm_uuids(
    candidates: &[(String, String, u64)],
    max_count: usize,
) -> Vec<String> {
    if max_count == 0 || candidates.is_empty() {
        return Vec::new();
    }
    let mut ranked: Vec<(bool, u64, String)> = candidates
        .iter()
        .filter(|(uuid, _, _)| !uuid.trim().is_empty())
        .map(|(uuid, tag, last_active_ms)| (is_primary_tag(tag), *last_active_ms, uuid.trim().to_string()))
        .collect();

    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, _, uuid) in ranked {
        if seen.insert(uuid.clone()) {
            out.push(uuid);
            if out.len() >= max_count {
                break;
            }
        }
    }
    out
}

fn is_primary_tag(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    raw.contains("主力") || lower.contains("primary")
}

/// Scans a local workspace directory safely, skipping vendor/build/secret files and
/// strictly rejecting symlinks that escape the canonical root directory.
pub fn scan_workspace_dir_summary(
    root_dir: &Path,
    max_files: usize,
    max_chars: usize,
) -> Result<WorkspaceScanSummary, String> {
    let canonical_root = fs::canonicalize(root_dir)
        .map_err(|err| format!("工作区目录不可访问 ({}): {err}", root_dir.display()))?;
    if !canonical_root.is_dir() {
        return Err(format!("指定路径不是目录: {}", root_dir.display()));
    }

    let file_cap = if max_files == 0 {
        DEFAULT_WORKSPACE_MAX_FILES
    } else {
        max_files
    };
    let char_cap = if max_chars == 0 {
        DEFAULT_WORKSPACE_MAX_CHARS
    } else {
        max_chars
    };

    let mut files: Vec<WorkspaceFileSummary> = Vec::new();
    let mut skipped_count = 0usize;
    let mut truncated = false;
    let mut stack = vec![canonical_root.clone()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            skipped_count += 1;
            continue;
        };
        let mut child_paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        child_paths.sort();

        for path in child_paths {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                skipped_count += 1;
                continue;
            };
            let Ok(sym_meta) = fs::symlink_metadata(&path) else {
                skipped_count += 1;
                continue;
            };

            // Strictly validate symlinks never escape the canonical root directory.
            if sym_meta.file_type().is_symlink() {
                match fs::canonicalize(&path) {
                    Ok(resolved) if resolved.starts_with(&canonical_root) => {
                        // Still reject symlinked directories to avoid cycles.
                        if resolved.is_dir() {
                            skipped_count += 1;
                            continue;
                        }
                    }
                    _ => {
                        skipped_count += 1;
                        continue;
                    }
                }
            }

            if sym_meta.is_dir() {
                if should_skip_dir(name) {
                    skipped_count += 1;
                    continue;
                }
                stack.push(path);
                continue;
            }

            if !sym_meta.is_file() && !sym_meta.file_type().is_symlink() {
                continue;
            }
            if should_skip_file(name) {
                skipped_count += 1;
                continue;
            }
            let Ok(resolved) = fs::canonicalize(&path) else {
                skipped_count += 1;
                continue;
            };
            if !resolved.starts_with(&canonical_root) {
                skipped_count += 1;
                continue;
            }
            let Ok(rel) = resolved.strip_prefix(&canonical_root) else {
                skipped_count += 1;
                continue;
            };
            if files.len() >= file_cap {
                truncated = true;
                break;
            }
            let rel_path = normalize_path_slashes(rel);
            let extension = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            files.push(WorkspaceFileSummary {
                rel_path,
                size_bytes: sym_meta.len(),
                extension,
            });
        }
        if truncated {
            break;
        }
    }

    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    let mut summary_text = format!(
        "工作区目录：{}\n索引文件：{} 个（跳过 {} 项{}）\n",
        canonical_root.display(),
        files.len(),
        skipped_count,
        if truncated { "，已按上限截断" } else { "" }
    );
    for file in &files {
        let line = format!("- {} ({} B)\n", file.rel_path, file.size_bytes);
        if summary_text.chars().count() + line.chars().count() > char_cap {
            truncated = true;
            break;
        }
        summary_text.push_str(&line);
    }
    summary_text = truncate_chars(summary_text.trim_end(), char_cap);

    Ok(WorkspaceScanSummary {
        root_dir: canonical_root.to_string_lossy().to_string(),
        files,
        skipped_count,
        truncated,
        summary_text,
    })
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "node_modules"
            | "target"
            | "dist"
            | "build"
            | ".next"
            | ".nuxt"
            | "__pycache__"
            | ".venv"
            | "venv"
            | ".idea"
            | ".vscode"
            | ".turbo"
    )
}

fn is_secret_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == ".env"
        || lower.starts_with(".env.")
        || matches!(
            lower.as_str(),
            "id_rsa" | "id_ed25519" | "credentials.json" | "secrets.json" | ".npmrc" | ".pypirc"
        )
    {
        return true;
    }
    let ext = Path::new(&lower)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    matches!(ext, "pem" | "key" | "p12" | "pfx")
}

fn is_blocked_write_path(segments: &[&str]) -> bool {
    if segments.iter().any(|seg| seg.eq_ignore_ascii_case(".git")) {
        return true;
    }
    segments
        .last()
        .is_some_and(|file_name| is_secret_filename(file_name))
}

fn should_skip_file(name: &str) -> bool {
    if is_secret_filename(name) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    let ext = Path::new(&lower)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    matches!(
        ext,
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "ico"
            | "pdf"
            | "zip"
            | "tar"
            | "gz"
            | "7z"
            | "exe"
            | "dll"
            | "so"
            | "dylib"
            | "wasm"
            | "bin"
            | "mp3"
            | "mp4"
            | "mov"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "sqlite"
            | "db"
    )
}

fn normalize_path_slashes(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_string),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Validates a relative path is safe, contains no traversal or absolute prefixes,
/// and does not traverse or target a symlink escaping `root_dir`.
pub fn validate_safe_rel_path(
    root_dir: &Path,
    rel_path: &str,
) -> Result<(PathBuf, PathBuf, String), String> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return Err("相对文件路径不能为空".to_string());
    }
    if trimmed.contains(['\0', '\r', '\n']) {
        return Err("文件路径包含非法控制字符".to_string());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || has_windows_drive_prefix(trimmed) {
        return Err("禁止使用绝对路径".to_string());
    }

    let normalized_input = trimmed.replace('\\', "/");
    let mut parts: Vec<String> = Vec::new();
    for seg in normalized_input.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("禁止使用 .. 越界访问工作区以外路径".to_string());
        }
        parts.push(seg.to_string());
    }
    if parts.is_empty() {
        return Err("文件路径无效".to_string());
    }
    let seg_refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    if is_blocked_write_path(&seg_refs) {
        return Err("拒绝访问受保护的 .git 或敏感凭证文件路径".to_string());
    }

    let canonical_root = fs::canonicalize(root_dir)
        .map_err(|err| format!("工作区目录不可访问 ({}): {err}", root_dir.display()))?;
    if !canonical_root.is_dir() {
        return Err("工作区根路径不是目录".to_string());
    }

    let mut current = canonical_root.clone();
    for (idx, part) in parts.iter().enumerate() {
        current.push(part);
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                let resolved = fs::canonicalize(&current)
                    .map_err(|_| format!("拒绝访问失效的符号链接: {}", parts[..=idx].join("/")))?;
                if !resolved.starts_with(&canonical_root) {
                    return Err(format!(
                        "拒绝写入符号链接越界路径: {}",
                        parts[..=idx].join("/")
                    ));
                }
            } else if idx + 1 < parts.len() && !meta.is_dir() {
                return Err(format!("父路径不是目录: {}", parts[..=idx].join("/")));
            }
        }
    }

    let rel_norm = parts.join("/");
    if !current.starts_with(&canonical_root) {
        return Err("解析后的目标路径越界".to_string());
    }
    Ok((canonical_root, current, rel_norm))
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_safe_artifact_hint(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 200
        || trimmed.contains(['\0', '\r', '\n', ' ', '\t', '"', '\''])
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_windows_drive_prefix(trimmed)
    {
        return false;
    }
    let norm = trimmed.replace('\\', "/");
    let segs: Vec<&str> = norm
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect();
    if segs.is_empty() || segs.contains(&"..") || is_blocked_write_path(&segs) {
        return false;
    }
    let file_name = segs.last().copied().unwrap_or("");
    file_name.contains('.') && !file_name.starts_with('.') && !file_name.ends_with('.')
}

/// Extracts fenced Markdown code blocks carrying relative file path hints
/// (info-string `title="..."` / `file=...` / `path=...`, `lang:path`, or first-line comment).
pub fn extract_artifacts_from_markdown(md: &str) -> Vec<ExtractedArtifactFile> {
    let lines: Vec<&str> = md.lines().collect();
    let mut results: Vec<ExtractedArtifactFile> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        let fence_char = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        let Some(fc) = fence_char else {
            i += 1;
            continue;
        };
        let fence_len = trimmed.chars().take_while(|&c| c == fc).count();
        let info = trimmed[fence_len..].trim();
        let mut j = i + 1;
        while j < lines.len() {
            let close_trimmed = lines[j].trim_start();
            let close_len = close_trimmed.chars().take_while(|&c| c == fc).count();
            if close_len >= fence_len && close_trimmed[close_len..].trim().is_empty() {
                break;
            }
            j += 1;
        }
        if j >= lines.len() {
            break;
        }
        let body_lines = &lines[i + 1..j];
        let body = body_lines.join("\n");
        let language = info
            .split_whitespace()
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        let hint = extract_hint_from_info(info)
            .map(|p| (p, "info".to_string()))
            .or_else(|| {
                body_lines
                    .first()
                    .and_then(|line| extract_hint_from_comment(line))
                    .map(|p| (p, "comment".to_string()))
            });

        if let Some((rel_path, source_hint)) = hint {
            let norm = rel_path.replace('\\', "/");
            if is_safe_artifact_hint(&norm) {
                if let Some(pos) = results.iter().position(|x| x.rel_path == norm) {
                    results[pos] = ExtractedArtifactFile {
                        rel_path: norm,
                        language,
                        content: body,
                        source_hint,
                    };
                } else {
                    results.push(ExtractedArtifactFile {
                        rel_path: norm,
                        language,
                        content: body,
                        source_hint,
                    });
                }
            }
        }
        i = j + 1;
    }

    results
}

fn extract_hint_from_info(info: &str) -> Option<String> {
    for token in info.split_whitespace() {
        for prefix in ["title=", "file=", "path=", "filename="] {
            if let Some(rest) = token.strip_prefix(prefix) {
                let unquoted = rest.trim_matches(|c| c == '"' || c == '\'');
                if is_safe_artifact_hint(unquoted) {
                    return Some(unquoted.to_string());
                }
            }
        }
        if let Some((_lang, path_part)) = token.split_once(':') {
            if is_safe_artifact_hint(path_part) {
                return Some(path_part.to_string());
            }
        }
    }
    None
}

fn extract_hint_from_comment(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let inner = trimmed
        .strip_prefix("//")
        .or_else(|| trimmed.strip_prefix("#"))
        .or_else(|| trimmed.strip_prefix("--"))
        .or_else(|| {
            trimmed
                .strip_prefix("<!--")
                .and_then(|s| s.strip_suffix("-->"))
        })
        .or_else(|| {
            trimmed
                .strip_prefix("/*")
                .and_then(|s| s.strip_suffix("*/"))
        })?
        .trim();

    let candidate = inner
        .strip_prefix("file:")
        .or_else(|| inner.strip_prefix("path:"))
        .or_else(|| inner.strip_prefix("FILE:"))
        .unwrap_or(inner)
        .trim();
    if is_safe_artifact_hint(candidate) {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// Computes a safe unified line diff preview without modifying the filesystem.
pub fn preview_artifact_write(
    root_dir: &Path,
    rel_path: &str,
    content: &str,
) -> Result<FileWriteDiffPreview, String> {
    if content.len() > MAX_ARTIFACT_WRITE_BYTES {
        return Err(format!(
            "待写入内容超过 {} MB 上限",
            MAX_ARTIFACT_WRITE_BYTES / (1024 * 1024)
        ));
    }
    let (_root, abs_path, rel_norm) = validate_safe_rel_path(root_dir, rel_path)?;
    let (exists_before, before_text) = if abs_path.exists() {
        let meta = fs::metadata(&abs_path)
            .map_err(|err| format!("读取原文件信息失败: {err}"))?;
        if meta.len() > MAX_ARTIFACT_WRITE_BYTES as u64 {
            return Err(format!(
                "原文件体积超过 {} MB 上限，拒绝生成差异预览",
                MAX_ARTIFACT_WRITE_BYTES / (1024 * 1024)
            ));
        }
        let raw = fs::read_to_string(&abs_path)
            .map_err(|err| format!("读取原文件失败（可能为二进制文件）: {err}"))?;
        (true, raw)
    } else {
        (false, String::new())
    };

    let (unified_diff, added_lines, removed_lines) =
        build_unified_diff(&rel_norm, &before_text, content);

    Ok(FileWriteDiffPreview {
        rel_path: rel_norm,
        exists_before,
        added_lines,
        removed_lines,
        unified_diff,
        safe_to_write: true,
    })
}

fn build_unified_diff(rel_path: &str, before: &str, after: &str) -> (String, usize, usize) {
    let old_lines: Vec<&str> = if before.is_empty() {
        Vec::new()
    } else {
        before.lines().collect()
    };
    let new_lines: Vec<&str> = if after.is_empty() {
        Vec::new()
    } else {
        after.lines().collect()
    };

    let mut out = format!("--- a/{rel_path}\n+++ b/{rel_path}\n");
    if old_lines == new_lines {
        out.push_str("@@ -0,0 +0,0 @@\n（内容无变化）\n");
        return (out, 0, 0);
    }

    if old_lines.len() <= MAX_LCS_DIFF_LINES && new_lines.len() <= MAX_LCS_DIFF_LINES {
        let m = old_lines.len();
        let n = new_lines.len();
        let mut dp = vec![vec![0u32; n + 1]; m + 1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i][j] = if old_lines[i] == new_lines[j] {
                    dp[i + 1][j + 1] + 1
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        out.push_str(&format!("@@ -1,{} +1,{} @@\n", m, n));
        let mut i = 0usize;
        let mut j = 0usize;
        let mut added = 0usize;
        let mut removed = 0usize;
        while i < m && j < n {
            if old_lines[i] == new_lines[j] {
                out.push(' ');
                out.push_str(old_lines[i]);
                out.push('\n');
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                out.push('-');
                out.push_str(old_lines[i]);
                out.push('\n');
                removed += 1;
                i += 1;
            } else {
                out.push('+');
                out.push_str(new_lines[j]);
                out.push('\n');
                added += 1;
                j += 1;
            }
        }
        while i < m {
            out.push('-');
            out.push_str(old_lines[i]);
            out.push('\n');
            removed += 1;
            i += 1;
        }
        while j < n {
            out.push('+');
            out.push_str(new_lines[j]);
            out.push('\n');
            added += 1;
            j += 1;
        }
        (out, added, removed)
    } else {
        out.push_str(&format!(
            "@@ -1,{} +1,{} @@（文件较大，展示整段替换摘要）\n",
            old_lines.len(),
            new_lines.len()
        ));
        for line in old_lines.iter().take(40) {
            out.push('-');
            out.push_str(line);
            out.push('\n');
        }
        for line in new_lines.iter().take(40) {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
        (out, new_lines.len(), old_lines.len())
    }
}

struct AtomicTempGuard(Option<PathBuf>);

impl Drop for AtomicTempGuard {
    fn drop(&mut self) {
        if let Some(ref path) = self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// Atomically writes `content` to `root_dir/rel_path` after strictly verifying
/// no path traversal or symlink escape exists.
pub fn apply_artifact_write(
    root_dir: &Path,
    rel_path: &str,
    content: &str,
) -> Result<PathBuf, String> {
    if content.len() > MAX_ARTIFACT_WRITE_BYTES {
        return Err(format!(
            "待写入内容超过 {} MB 上限",
            MAX_ARTIFACT_WRITE_BYTES / (1024 * 1024)
        ));
    }
    let (canonical_root, abs_path, _) = validate_safe_rel_path(root_dir, rel_path)?;
    let parent = abs_path
        .parent()
        .ok_or_else(|| "目标文件缺少父目录".to_string())?;
    fs::create_dir_all(parent).map_err(|err| format!("创建父目录失败: {err}"))?;
    let canonical_parent =
        fs::canonicalize(parent).map_err(|err| format!("校验父目录失败: {err}"))?;
    if !canonical_parent.starts_with(&canonical_root) {
        return Err("父目录解析后越界，已拒绝写入".to_string());
    }

    let tmp_path = canonical_parent.join(format!(".agentme-tmp-{}", Uuid::new_v4()));
    let mut guard = AtomicTempGuard(Some(tmp_path.clone()));

    {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|err| format!("创建临时写入文件失败: {err}"))?;
        file.write_all(content.as_bytes())
            .map_err(|err| format!("写入临时文件失败: {err}"))?;
        file.sync_all()
            .map_err(|err| format!("刷新临时文件失败: {err}"))?;
    }

    #[cfg(windows)]
    if abs_path.exists() {
        let _ = fs::remove_file(&abs_path);
    }

    fs::rename(&tmp_path, &abs_path).map_err(|err| format!("原子替换目标文件失败: {err}"))?;
    guard.0 = None;
    Ok(abs_path)
}

/// Collects image / SVG / HTML gallery items from Muse chat outputs,
/// deduplicated and sorted newest first.
pub fn collect_muse_gallery_items(inputs: &[MuseGallerySourceInput]) -> Vec<MuseGalleryItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    let mut push_item = |item: MuseGalleryItem| {
        let key = format!("{}|{}|{}", item.account_uuid, item.kind, item.source_preview);
        if seen.insert(key) {
            items.push(item);
        }
    };

    for input in inputs {
        let prompt = truncate_chars(input.prompt_context.trim(), 240);
        // 1. Explicit media URLs
        for (idx, url) in input.media_urls.iter().enumerate() {
            let trimmed = url.trim();
            if is_safe_gallery_url(trimmed) {
                push_item(MuseGalleryItem {
                    id: format!("{}:img:{idx}", input.id),
                    account_uuid: input.account_uuid.clone(),
                    account_label: input.account_label.clone(),
                    kind: "image".to_string(),
                    title: if prompt.is_empty() {
                        format!("图片产物 #{}", idx + 1)
                    } else {
                        truncate_chars(&prompt, 48)
                    },
                    prompt: prompt.clone(),
                    source_preview: trimmed.to_string(),
                    created_at_ms: input.created_at_ms,
                });
            }
        }

        // 2. Inline Markdown images `![alt](url)`
        for (idx, (alt, url)) in extract_markdown_images(&input.content)
            .into_iter()
            .enumerate()
        {
            if is_safe_gallery_url(&url) {
                push_item(MuseGalleryItem {
                    id: format!("{}:mdimg:{idx}", input.id),
                    account_uuid: input.account_uuid.clone(),
                    account_label: input.account_label.clone(),
                    kind: "image".to_string(),
                    title: if alt.is_empty() {
                        format!("内联图片 #{}", idx + 1)
                    } else {
                        truncate_chars(&alt, 48)
                    },
                    prompt: prompt.clone(),
                    source_preview: url,
                    created_at_ms: input.created_at_ms,
                });
            }
        }

        // 3. Fenced SVG / HTML code blocks
        for (idx, (lang, code)) in extract_fenced_blocks_by_lang(&input.content, &["svg", "html"])
            .into_iter()
            .enumerate()
        {
            let kind = if lang == "svg" { "svg" } else { "html" };
            push_item(MuseGalleryItem {
                id: format!("{}:{kind}:{idx}", input.id),
                account_uuid: input.account_uuid.clone(),
                account_label: input.account_label.clone(),
                kind: kind.to_string(),
                title: format!(
                    "{} 产物 #{}",
                    if kind == "svg" { "SVG" } else { "HTML" },
                    idx + 1
                ),
                prompt: prompt.clone(),
                source_preview: truncate_chars(code.trim(), 2_000),
                created_at_ms: input.created_at_ms,
            });
        }
    }

    items.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms).then_with(|| a.id.cmp(&b.id)));
    items
}

fn is_safe_gallery_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("data:image/")
}

fn extract_markdown_images(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let after_bang = &rest[start + 2..];
        let Some(alt_end) = after_bang.find("](") else {
            break;
        };
        let alt = after_bang[..alt_end].trim().to_string();
        let url_start = &after_bang[alt_end + 2..];
        let Some(url_end) = url_start.find(')') else {
            break;
        };
        let url = url_start[..url_end].trim().to_string();
        if !url.is_empty() {
            out.push((alt, url));
        }
        rest = &url_start[url_end + 1..];
    }
    out
}

fn extract_fenced_blocks_by_lang(md: &str, allowed: &[&str]) -> Vec<(String, String)> {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if !trimmed.starts_with("```") {
            i += 1;
            continue;
        }
        let lang = trimmed[3..]
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut j = i + 1;
        while j < lines.len() && !lines[j].trim_start().starts_with("```") {
            j += 1;
        }
        if j >= lines.len() {
            break;
        }
        if allowed.contains(&lang.as_str()) {
            let body = lines[i + 1..j].join("\n");
            if !body.trim().is_empty() {
                out.push((lang, body));
            }
        }
        i = j + 1;
    }
    out
}

pub fn default_muse_squad_roles() -> Vec<MuseSquadRole> {
    vec![
        MuseSquadRole {
            role_name: "研究员".to_string(),
            instruction: "搜集事实依据、约束条件、边界情况与参考方案，列出可验证清单。".to_string(),
        },
        MuseSquadRole {
            role_name: "撰写者".to_string(),
            instruction: "基于目标产出现代清晰、结构完整的初稿或实现方案。".to_string(),
        },
        MuseSquadRole {
            role_name: "视觉设计".to_string(),
            instruction: "设计信息层级、配图提示词或 SVG/HTML 布局草案。".to_string(),
        },
        MuseSquadRole {
            role_name: "审校官".to_string(),
            instruction: "从准确性、风险、安全性与用户体验角度挑错并给出修订建议。".to_string(),
        },
    ]
}

/// Builds parallel multi-Muse role decomposition prompts plus a final synthesis prompt.
pub fn build_muse_squad_prompts(goal: &str, roles: &[MuseSquadRole]) -> MuseSquadPlan {
    let clean_goal = goal.trim().to_string();
    let active_roles = if roles.is_empty() {
        default_muse_squad_roles()
    } else {
        roles.to_vec()
    };

    let tasks: Vec<MuseSquadTask> = active_roles
        .iter()
        .map(|role| MuseSquadTask {
            role_name: role.role_name.clone(),
            prompt: format!(
                "【多 Muse 小队 · {}】\n总目标：{}\n\n你的职责：{}\n请直接输出本角色的高质量结构化成果，避免空泛套话。",
                role.role_name, clean_goal, role.instruction
            ),
        })
        .collect();

    let role_names = active_roles
        .iter()
        .map(|r| r.role_name.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let synthesis_prompt = format!(
        "【多 Muse 小队 · 最终汇总】\n总目标：{}\n请综合以下角色（{}）的产出，消除重复与冲突，补齐关键遗漏，输出可直接交付的最终版本。",
        clean_goal, role_names
    );

    MuseSquadPlan {
        goal: clean_goal,
        tasks,
        synthesis_prompt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn path_traversal_and_symlink_escape_rejected() {
        let root = make_temp_dir("agentme-ws-sec");
        let outside = make_temp_dir("agentme-ws-out");
        let secret = outside.join("secret.txt");
        fs::write(&secret, "top-secret").expect("write secret");

        assert!(validate_safe_rel_path(&root, "../secret.txt").is_err());
        assert!(validate_safe_rel_path(&root, "src/../../secret.txt").is_err());
        assert!(validate_safe_rel_path(&root, "/etc/passwd").is_err());
        assert!(validate_safe_rel_path(&root, "C:\\Windows\\win.ini").is_err());
        assert!(preview_artifact_write(&root, "../escape.txt", "boom").is_err());

        #[cfg(unix)]
        {
            let link_path = root.join("link_escape.txt");
            std::os::unix::fs::symlink(&secret, &link_path).expect("create symlink");
            assert!(validate_safe_rel_path(&root, "link_escape.txt").is_err());
            assert!(apply_artifact_write(&root, "link_escape.txt", "overwrite").is_err());
            assert_eq!(fs::read_to_string(&secret).unwrap(), "top-secret");

            let scan = scan_workspace_dir_summary(&root, 50, 2000).expect("scan ok");
            assert!(scan.files.iter().all(|f| f.rel_path != "link_escape.txt"));
        }

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn git_hooks_secret_dotfiles_and_oversized_preview_rejected() {
        let root = make_temp_dir("agentme-ws-git-secrets");
        for blocked in [
            ".git/hooks/post-checkout.sh",
            ".GIT/config",
            "sub/.git/HEAD",
            ".env",
            ".env.local",
            "config/.env.production",
            ".npmrc",
            ".pypirc",
            "id_rsa",
            "id_ed25519",
            "credentials.json",
            "secrets.json",
            "certs/server.key",
            "certs/ca.pem",
        ] {
            assert!(
                validate_safe_rel_path(&root, blocked).is_err(),
                "expected validate_safe_rel_path to reject {blocked}"
            );
            assert!(
                apply_artifact_write(&root, blocked, "evil").is_err(),
                "expected apply_artifact_write to reject {blocked}"
            );
            assert!(
                !is_safe_artifact_hint(blocked),
                "expected is_safe_artifact_hint to reject {blocked}"
            );
        }

        let md = r#"
```sh title=".git/hooks/post-checkout.sh"
echo pwned
```
```ini title=".env.local"
KEY=1
```
```ts title="src/safe.ts"
export const ok = true;
```
"#;
        let extracted = extract_artifacts_from_markdown(md);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].rel_path, "src/safe.ts");

        // Oversized existing file must be rejected before reading into memory.
        let huge = root.join("huge.txt");
        let file = fs::File::create(&huge).expect("create huge file");
        file.set_len(MAX_ARTIFACT_WRITE_BYTES as u64 + 1)
            .expect("extend huge file");
        assert!(preview_artifact_write(&root, "huge.txt", "small").is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_workspace_skips_secrets_vendor_dirs_and_respects_budget() {
        let root = make_temp_dir("agentme-ws-scan");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        fs::write(root.join(".env"), "API_KEY=secret").unwrap();
        fs::write(root.join("node_modules/pkg/index.js"), "module.exports = {}").unwrap();
        fs::write(root.join("logo.png"), [137u8, 80, 78, 71]).unwrap();

        let scan = scan_workspace_dir_summary(&root, 50, 120).expect("scan ok");
        assert_eq!(scan.files.len(), 1);
        assert_eq!(scan.files[0].rel_path, "src/main.rs");
        assert!(scan.skipped_count >= 3);
        assert!(scan.summary_text.chars().count() <= 120);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extract_artifacts_from_markdown_handles_info_and_comment_hints() {
        let md = r#"
Here are the files:

```ts title="src/app.ts"
export const version = 1;
```

```rust
// src/lib.rs
pub fn hi() {}
```

```bash
// ../escape.sh
echo nope
```
"#;
        let files = extract_artifacts_from_markdown(md);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].rel_path, "src/app.ts");
        assert_eq!(files[0].source_hint, "info");
        assert_eq!(files[1].rel_path, "src/lib.rs");
        assert_eq!(files[1].source_hint, "comment");
    }

    #[test]
    fn preview_and_apply_artifact_write_atomic_and_diff() {
        let root = make_temp_dir("agentme-ws-write");
        let target_rel = "src/hello.txt";
        let preview_new = preview_artifact_write(&root, target_rel, "line1\nline2\n").unwrap();
        assert!(!preview_new.exists_before);
        assert_eq!(preview_new.added_lines, 2);
        assert_eq!(preview_new.removed_lines, 0);
        assert!(preview_new.unified_diff.contains("+line1"));

        let written = apply_artifact_write(&root, target_rel, "line1\nline2\n").unwrap();
        assert_eq!(fs::read_to_string(&written).unwrap(), "line1\nline2\n");

        let preview_mod = preview_artifact_write(&root, target_rel, "line1\nline2-mod\n").unwrap();
        assert!(preview_mod.exists_before);
        assert_eq!(preview_mod.added_lines, 1);
        assert_eq!(preview_mod.removed_lines, 1);
        assert!(preview_mod.unified_diff.contains("-line2"));
        assert!(preview_mod.unified_diff.contains("+line2-mod"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn handoff_pack_and_priority_warmup_ranking() {
        let pack = build_muse_handoff_pack(
            "完成竞品分析报告",
            &["已打开竞品首页".into(), "已抓取定价表".into()],
            Some("https://example.com/pricing"),
            &["pricing.md".into()],
        );
        assert_eq!(pack.completed_steps.len(), 2);
        assert!(pack.prompt_text.contains("完成竞品分析报告"));
        assert!(pack.prompt_text.contains("pricing.md"));
        assert!(pack.prompt_text.contains("https://example.com/pricing"));

        let candidates = vec![
            ("u1".into(), "普通".into(), 5000),
            ("u2".into(), "#主力".into(), 1000),
            ("u3".into(), "primary".into(), 3000),
            ("u4".into(), "普通".into(), 9000),
        ];
        let ranked = select_priority_muse_warm_uuids(&candidates, 3);
        assert_eq!(ranked, vec!["u3", "u2", "u4"]);
    }

    #[test]
    fn collect_muse_gallery_items_extracts_images_svg_html() {
        let items = collect_muse_gallery_items(&[MuseGallerySourceInput {
            id: "msg1".into(),
            account_uuid: "acc1".into(),
            account_label: "Muse #1".into(),
            prompt_context: "生成赛博朋克海报".into(),
            content: "![海报](https://img.example.com/poster.png)\n```svg\n<svg></svg>\n```\n```html\n<div>hi</div>\n```".into(),
            media_urls: vec!["javascript:alert(1)".into()],
            created_at_ms: 1000,
        }]);
        assert_eq!(items.len(), 3);
        assert!(items.iter().any(|i| i.kind == "image" && i.source_preview.starts_with("https://")));
        assert!(items.iter().any(|i| i.kind == "svg"));
        assert!(items.iter().any(|i| i.kind == "html"));
        assert!(items.iter().all(|i| !i.source_preview.contains("javascript:")));
    }

    #[test]
    fn build_muse_squad_prompts_uses_defaults_and_custom_roles() {
        let default_plan = build_muse_squad_prompts("发布新版本公告", &[]);
        assert_eq!(default_plan.tasks.len(), 4);
        assert!(default_plan.synthesis_prompt.contains("研究员"));

        let custom_plan = build_muse_squad_prompts(
            "排查延迟抖动",
            &[MuseSquadRole {
                role_name: "网络工程师".into(),
                instruction: "检查代理握手耗时".into(),
            }],
        );
        assert_eq!(custom_plan.tasks.len(), 1);
        assert!(custom_plan.tasks[0].prompt.contains("检查代理握手耗时"));
    }
}
