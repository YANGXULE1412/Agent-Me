use super::*;
use crate::providers::ProviderId;

pub(super) fn account(store: &mut AccountsStoreFile, provider_id: ProviderId, id: &str) -> Account {
  let key = AccountKey { provider_id, uuid:id.to_owned() };
  store.accounts.push(serde_json::from_value(json!({
    "uuid":id,"alias":"test","providerId":key.provider_id,"createdAtMs":5,
    "authState":"authenticated","authUpdatedAtMs":101
  })).unwrap());
  Account::current(store, &key).unwrap()
}

#[test]
fn requires_exact_local_manager_and_approved_command_types() {
  let url = |raw| url::Url::parse(raw).unwrap();
  for source in ["tauri://localhost/index.html", "http://tauri.localhost/"] {
    assert!(manager_origin("manager", &url(source)));
    assert!(!manager_origin("desktop-draft", &url(source)));
    assert!(!manager_origin("webview", &url(source)));
  }
  for source in ["https://app.hark.com/", "https://tauri.localhost.invalid/",
      "http://localhost:3000/", "tauri://localhost/desktop-draft.html"] {
    assert!(!manager_origin("manager", &url(source)));
  }
  for request in [json!({"kind":"run"}), json!({"kind":"decide","id":"a","approve":true,"target":"other"}),
    json!({"kind":"setDesktop","enabled":true,"autoApprove":true})] {
    assert!(serde_json::from_value::<Request>(request).is_err());
  }
  let cap: Value = serde_json::from_str(include_str!("../../../capabilities/local-controls.json")).unwrap();
  assert!(cap.get("windows").is_none() && cap.get("remote").is_none());
  assert_eq!(cap["webviews"], json!(["manager"]));
  assert_eq!(cap["platforms"], json!(["macOS","windows"]));
}

#[test]
fn reserved_shortcut_normalizes_modifier_order_and_platform_aliases() {
  assert!(is_stop_shortcut("Shift+Alt+CmdOrCtrl+F12"));
  #[cfg(target_os = "macos")]
  assert!(is_stop_shortcut("Cmd+Shift+Option+F12"));
  #[cfg(windows)]
  assert!(is_stop_shortcut("Ctrl+Shift+Alt+F12"));
  for value in ["Ctrl+Shift+F12", "Shift+CmdOrCtrl+Alt+F11", "", "invalid"] {
    assert!(!is_stop_shortcut(value));
  }
}

#[test]
fn grant_expires_on_relogin_cleanup_or_logout() {
  let mut store = AccountsStoreFile::default();
  let a = account(&mut store, ProviderId::hark(), "a");
  store.accounts[0].auth_updated_at_ms += 1;
  assert!(!a.valid(&store));
  store.accounts[0].auth_updated_at_ms -= 1;
  store.pending_login_clear.push(a.key.clone());
  assert!(!a.valid(&store));
  store.pending_login_clear.clear();
  store.accounts[0].auth_state = AuthState::LoggedOut;
  assert!(!a.valid(&store));
}
