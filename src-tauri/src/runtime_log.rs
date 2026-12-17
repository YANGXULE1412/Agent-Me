//! 软件运行日志。
//!
//! 从程序坞或桌面打开时 stderr 没人看，内存回收、更新失败、代理恢复这类诊断输出会全部丢失。
//! `applog!` 在照常写 stderr 的同时，把同一行追加到应用数据目录下的 `logs/agentme-runtime.log`。
//! 文件超过 1 MiB 就轮换成 `agentme-runtime.1.log`，最多保留两份（约 2 MiB）。
//! 导出「协议抓包诊断」时会附上日志末尾，方便排查。

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 1024 * 1024;
const LOG_FILE: &str = "agentme-runtime.log";
const ROTATED_FILE: &str = "agentme-runtime.1.log";

/// 把一行写进 stderr 和运行日志文件，用法同 `eprintln!`。
#[macro_export]
macro_rules! applog {
  ($($arg:tt)*) => {{
    let __applog_line = format!($($arg)*);
    eprintln!("{}", __applog_line);
    $crate::runtime_log::append(&__applog_line);
  }};
}

struct RuntimeLog {
  dir: PathBuf,
  max_bytes: u64,
  file: Option<File>,
  size: u64,
}

impl RuntimeLog {
  fn open(dir: &Path, max_bytes: u64) -> std::io::Result<Self> {
    std::fs::create_dir_all(dir)?;
    let file = OpenOptions::new().create(true).append(true).open(dir.join(LOG_FILE))?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    Ok(Self { dir: dir.to_path_buf(), max_bytes, file: Some(file), size })
  }

  fn write_line(&mut self, now_ms: u64, line: &str) {
    let stamped = format!("[{}] {}\n", format_utc_ms(now_ms), line.trim_end());
    let len = stamped.len() as u64;
    if self.size > 0 && self.size + len > self.max_bytes {
      self.rotate();
    }
    if let Some(file) = self.file.as_mut() {
      if file.write_all(stamped.as_bytes()).is_ok() {
        self.size += len;
      }
    }
  }

  fn rotate(&mut self) {
    self.file = None;
    let _ = std::fs::rename(self.dir.join(LOG_FILE), self.dir.join(ROTATED_FILE));
    self.file = OpenOptions::new()
      .create(true)
      .append(true)
      .open(self.dir.join(LOG_FILE))
      .ok();
    self.size = 0;
  }
}

static LOG: OnceLock<Mutex<RuntimeLog>> = OnceLock::new();

/// 启动时调用一次；之前的输出只进 stderr。
pub fn init(app_data_dir: &Path) {
  if LOG.get().is_some() {
    return;
  }
  match RuntimeLog::open(&log_dir(app_data_dir), MAX_LOG_BYTES) {
    Ok(log) => {
      let _ = LOG.set(Mutex::new(log));
    }
    Err(err) => eprintln!("[runtime-log] 无法打开运行日志: {err}"),
  }
}

pub fn append(line: &str) {
  if let Some(lock) = LOG.get() {
    let mut log = lock.lock().unwrap_or_else(|e| e.into_inner());
    log.write_line(crate::storage::now_ms(), line);
  }
}

pub fn log_dir(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join("logs")
}

/// 读取最近的日志（含已轮换的一份），最多返回末尾 `max_bytes` 字节。
pub fn read_tail(app_data_dir: &Path, max_bytes: u64) -> String {
  read_tail_from(&log_dir(app_data_dir), max_bytes)
}

fn read_tail_from(dir: &Path, max_bytes: u64) -> String {
  let current = tail_bytes(&dir.join(LOG_FILE), max_bytes);
  let remaining = max_bytes.saturating_sub(current.len() as u64);
  let mut out = if remaining > 0 { tail_bytes(&dir.join(ROTATED_FILE), remaining) } else { Vec::new() };
  out.extend_from_slice(&current);
  let text = String::from_utf8_lossy(&out).into_owned();
  // 截断处可能落在一行中间：去掉不完整的第一行。
  if out.len() as u64 >= max_bytes {
    if let Some(pos) = text.find('\n') {
      return text[pos + 1..].to_string();
    }
  }
  text
}

fn tail_bytes(path: &Path, max_bytes: u64) -> Vec<u8> {
  let Ok(mut file) = File::open(path) else { return Vec::new() };
  let len = file.metadata().map(|m| m.len()).unwrap_or(0);
  let start = len.saturating_sub(max_bytes);
  if file.seek(SeekFrom::Start(start)).is_err() {
    return Vec::new();
  }
  let mut buf = Vec::with_capacity((len - start) as usize);
  let _ = file.read_to_end(&mut buf);
  buf
}

/// 毫秒时间戳 → `2026-12-17T01:02:03.456Z`（UTC，不依赖时区库）。
fn format_utc_ms(ms: u64) -> String {
  let secs = ms / 1000;
  let days = (secs / 86_400) as i64;
  let sod = secs % 86_400;
  // Howard Hinnant 的 civil_from_days。
  let z = days + 719_468;
  let era = z.div_euclid(146_097);
  let doe = z.rem_euclid(146_097);
  let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = doy - (153 * mp + 2) / 5 + 1;
  let m = if mp < 10 { mp + 3 } else { mp - 9 };
  let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
  format!(
    "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
    sod / 3600,
    (sod / 60) % 60,
    sod % 60,
    ms % 1000
  )
}

#[cfg(test)]
mod tests {
  use super::*;

  fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agentme-runtime-log-{name}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
  }

  #[test]
  fn utc_timestamps_are_formatted_without_a_timezone_library() {
    assert_eq!(format_utc_ms(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(format_utc_ms(1_797_450_339_683), "2026-12-16T19:45:39.683Z");
    assert_eq!(format_utc_ms(951_782_400_000), "2000-02-29T00:00:00.000Z");
  }

  #[test]
  fn log_rotates_at_the_size_limit_and_keeps_one_previous_file() {
    let dir = temp_dir("rotate");
    let mut log = RuntimeLog::open(&dir, 200).unwrap();
    for i in 0..20 {
      log.write_line(1_000, &format!("line {i:02} {}", "x".repeat(20)));
    }
    let current = std::fs::metadata(dir.join(LOG_FILE)).unwrap().len();
    let rotated = std::fs::metadata(dir.join(ROTATED_FILE)).unwrap().len();
    assert!(current <= 200, "current log exceeded the limit: {current}");
    assert!(rotated <= 200, "rotated log exceeded the limit: {rotated}");
    let tail = read_tail_from(&dir, 10_000);
    assert!(tail.ends_with(&format!("line 19 {}\n", "x".repeat(20))), "{tail}");
    assert!(!tail.contains("line 00"), "only two files are kept");
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn tail_reads_across_the_rotated_file_and_drops_a_partial_first_line() {
    let dir = temp_dir("tail");
    std::fs::write(dir.join(ROTATED_FILE), "old-1\nold-2\n").unwrap();
    std::fs::write(dir.join(LOG_FILE), "new-1\nnew-2\n").unwrap();
    assert_eq!(read_tail_from(&dir, 1_000), "old-1\nold-2\nnew-1\nnew-2\n");
    assert_eq!(read_tail_from(&dir, 14), "new-1\nnew-2\n");
    assert_eq!(read_tail_from(&dir, 9), "new-2\n");
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn reopening_appends_and_continues_counting_existing_size() {
    let dir = temp_dir("reopen");
    {
      let mut log = RuntimeLog::open(&dir, 10_000).unwrap();
      log.write_line(0, "first");
    }
    let mut log = RuntimeLog::open(&dir, 10_000).unwrap();
    assert!(log.size > 0);
    log.write_line(0, "second");
    let text = std::fs::read_to_string(dir.join(LOG_FILE)).unwrap();
    assert_eq!(text.lines().count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
  }
}
