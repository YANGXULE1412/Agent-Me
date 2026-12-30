//! WidgetCenter belongs to the accessory containing the extension. Keep one
//! local connection for its lifetime. Only status, reload and navigation travel
//! over these pipes, never the snapshot, user text or account identifiers.
use std::{
  io::{BufRead, BufReader, Write},
  path::{Path, PathBuf},
  process::{Child, ChildStdin, Command, Stdio},
  sync::{mpsc, Mutex},
  time::Duration,
};
use tauri::AppHandle;
use url::Url;

struct Relay {
  child: Child,
  input: ChildStdin,
  replies: mpsc::Receiver<Option<bool>>,
}

static RELAY: Mutex<Option<Relay>> = Mutex::new(None);

fn executable(host: &Path) -> Option<PathBuf> {
  let mac = host.parent()?;
  let contents = mac.parent()?;
  if mac.file_name()? != "MacOS" || contents.file_name()? != "Contents" { return None; }
  Some(contents.join("Helpers/AgentMe Muse.app/Contents/MacOS/MuseWidgetHost"))
}

pub(super) fn bundled() -> bool {
  std::env::current_exe().ok().and_then(|p| executable(&p)).is_some_and(|p| p.is_file())
}

impl Relay {
  fn start(app: AppHandle) -> Option<Self> {
    let bin = executable(&std::env::current_exe().ok()?)?;
    let mut child = Command::new(bin).arg("--bridge")
      .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let input = child.stdin.take()?;
    let output = child.stdout.take()?;
    let (tx, replies) = mpsc::channel();
    let relay = Self { child, input, replies };
    // Never wait on an event loop or the manager's state lock while reading.
    std::thread::Builder::new().name("muse-widget".into()).spawn(move || {
      for line in BufReader::new(output).lines().map_while(Result::ok) {
        let present = match line.as_str() {
          "installed" => Some(true),
          "absent" => Some(false),
          "unknown" => None,
          _ => {
            if line.starts_with("agentme-widget://") && line.len() <= 128 {
              if let Ok(url) = Url::parse(&line) { super::opened(&app, &[url]); }
            }
            continue;
          }
        };
        if tx.send(present).is_err() { break; }
      }
    }).ok()?;
    Some(relay)
  }
}

impl Drop for Relay {
  fn drop(&mut self) {
    // An unresponsive check cannot authorize the next request. Discard the
    // process and its reply queue together. Normal app exit simply closes stdin.
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

// Called on the blocking pool. None means temporarily unknown, not uninstalled.
pub(super) fn installed(app: AppHandle) -> Option<bool> {
  let mut link = RELAY.lock().ok()?;
  if link.is_none() { *link = Relay::start(app); }
  let relay = link.as_mut()?;
  if relay.input.write_all(b"check\n").is_ok() {
    if let Ok(status) = relay.replies.recv_timeout(Duration::from_secs(3)) { return status; }
  }
  *link = None;
  None
}

pub(super) fn reload() {
  if let Ok(mut link) = RELAY.lock() {
    if let Some(relay) = link.as_mut() {
      if relay.input.write_all(b"reload\n").is_err() { *link = None; }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn resolves_only_the_embedded_accessory() {
    assert!(executable(Path::new("/tmp/target/release/AgentMe")).is_none());
    assert_eq!(executable(Path::new("/tmp/A B.app/Contents/MacOS/AgentMe")).unwrap(),
      Path::new("/tmp/A B.app/Contents/Helpers/AgentMe Muse.app/Contents/MacOS/MuseWidgetHost"));
  }
}
