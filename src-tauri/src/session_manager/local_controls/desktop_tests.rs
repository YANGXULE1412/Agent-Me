use super::*;
use super::super::tests::account;
use crate::providers::ProviderId;

#[derive(Default)]
struct MockMachine { calls: Vec<String>, generation: u64 }

impl Driver for MockMachine {
  fn resolve(&mut self, name: &str) -> Option<Target> {
    (name != "unknown").then(|| Target { pid:12, window:1, started:self.generation, name:name.into() })
  }
  fn apply(&mut self, target: &Target, action: &str) -> Result<(), &'static str> {
    self.calls.push(format!("{action}-{}", target.name));
    Ok(())
  }
  fn show_draft(&mut self, text: &str) -> Result<(), &'static str> {
    self.calls.push(text.into());
    Ok(())
  }
}

fn queue(d: &mut Desktop, store: &mut AccountsStoreFile, a: &Account, steps: Value, web: bool) -> bool {
  let id = Uuid::new_v4().to_string();
  d.register(a.clone(), &id, None);
  let nonce = d.turns[&id].nonce.clone();
  let reply = json!({"agentmeDesktop":nonce,"steps":steps}).to_string();
  store.cue_direct_chats.push(serde_json::from_value(json!({
    "providerId":a.key.provider_id,"accountUuid":a.key.uuid,
    "messages":[{"id":id,"role":"assistant","sender":a.key,"content":reply,"status":"done"}]
  })).unwrap());
  let accepted = d.accept(&a.key, &id, &reply, web);
  assert!(!d.accept(&a.key, &id, &reply, false));
  accepted
}

fn setup() -> (Desktop, MockMachine, AccountsStoreFile, Account, Account) {
  let mut store = AccountsStoreFile::default();
  let a = account(&mut store, ProviderId::muse(), "a");
  let b = account(&mut store, ProviderId::hark(), "b");
  (Desktop { enabled:true, ..Default::default() }, MockMachine::default(), store, a, b)
}

#[test]
fn defaults_closed_rejects_history_replay_wrong_sender_and_extra_fields() {
  let mut d = Desktop::default();
  let (_, _, _, a, b) = setup();
  d.register(a.clone(), "m", None);
  assert!(d.prompt(&a.key, "m").is_none());
  d.enabled = true;
  assert!(!d.accept(&a.key, "history", "{}", false));
  d.register(a.clone(), "m", None);
  assert!(d.prompt(&b.key, "m").is_none());
  let v = json!({"agentmeDesktop":d.turns["m"].nonce,"steps":[{"action":"focus","target":"App"}]});
  assert!(!d.accept(&b.key, "m", &v.to_string(), false));
  d.register(a.clone(), "m", None);
  assert!(!d.accept(&a.key, "m", &v.to_string(), false));
  d.register(a.clone(), "m", None);
  let bad = json!({"agentmeDesktop":d.turns["m"].nonce,"steps":[{"action":"focus","target":"App","approval":true}]});
  assert!(!d.accept(&a.key, "m", &bad.to_string(), false));
  assert!(d.queue.is_empty());
}

#[test]
fn fifo_account_switch_step_specific_approval_and_draft_isolation() {
  let (mut d, mut driver, mut store, a, b) = setup();
  store.settings.auto_approve = true;
  assert!(queue(&mut d, &mut store, &a, json!([
    {"action":"append","target":"draft","text":"one"},
    {"action":"replace","target":"draft","text":"two"},
    {"action":"clear","target":"draft"}
  ]), false));
  assert!(queue(&mut d, &mut store, &b, json!([{"action":"focus","target":"Second"}]), false));
  store.last_committed = Some(b.key.clone());
  for _ in 0..4 { assert!(d.tick(0, &store, &mut driver)); }
  assert_eq!(driver.calls, ["one"]);
  let first = d.waiting_id().unwrap();
  assert!(d.decide("forged", true).is_err());
  d.decide(&first, true).unwrap();
  assert!(d.decide(&first, true).is_err());
  d.tick(0, &store, &mut driver);
  d.tick(0, &store, &mut driver);
  let second = d.waiting_id().unwrap();
  assert_ne!(first, second);
  assert!(d.decide(&first, true).is_err());
  d.decide(&second, false).unwrap();
  assert!(!d.tick(0, &store, &mut driver));
  assert_eq!(driver.calls, ["one","two","focus-Second"]);
  assert!(queue(&mut d, &mut store, &b, json!([{"action":"append","target":"draft","text":"other"}]), false));
  assert!(!d.tick(0, &store, &mut driver));
  assert_eq!(driver.calls.len(), 3);
}

#[test]
fn hiding_or_switching_invalidates_pending_codes_and_stops_approved_actions() {
  for switched_to in [(0, 1), (1, 0)] {
    let (mut d, mut driver, mut store, a, _) = setup();
    assert!(queue(&mut d, &mut store, &a, json!([{"action":"clear","target":"draft"}]), false));
    d.tick(0, &store, &mut driver);
    let id = d.waiting_id().unwrap();
    let expires = d.queue[0].review.as_ref().unwrap().expires;
    d.update_context(switched_to.0, switched_to.1);
    assert!(d.decide(&id, true).is_err());
    let new_id = d.waiting_id().unwrap();
    assert_ne!(id, new_id);
    assert_eq!(expires, d.queue[0].review.as_ref().unwrap().expires);
    d.decide(&new_id, true).unwrap();
    assert!(d.has_approved_step());
    d.update_context(2, 2);
    assert!(!d.tick(0, &store, &mut driver));
    assert!(driver.calls.is_empty());
    assert!(d.decide(&new_id, true).is_err());
  }
}

#[test]
fn group_replies_are_bound_to_authenticated_members_and_exact_current_message() {
  let (mut d, mut driver, mut store, a, _) = setup();
  for (id, group) in [("m1","g1"), ("m2","g2")] {
    d.register(a.clone(), id, Some(group));
    let nonce = d.turns[id].nonce.clone();
    assert!(d.prompt(&a.key, id).unwrap().contains(&nonce));
    let reply = json!({"agentmeDesktop":nonce,"steps":[{"action":"focus","target":"Editor"}]}).to_string();
    store.group_chats.push(serde_json::from_value(json!({
      "id":group, "name":"Mock", "members":[a.key],
      "messages":[{"id":id,"role":"assistant","sender":a.key,"content":reply,"status":"done"}]
    })).unwrap());
    assert!(d.accept(&a.key, id, &reply, false));
  }
  store.group_chats[1].members.clear();
  assert!(d.tick(0, &store, &mut driver));
  assert!(!d.tick(0, &store, &mut driver));
  assert_eq!(driver.calls, ["focus-Editor"]);
}

#[test]
fn web_result_is_untrusted_and_changed_window_or_message_invalidates_approval() {
  let (mut d, mut driver, mut store, a, _) = setup();
  for i in 0..3 {
    assert!(queue(&mut d, &mut store, &a, json!([{"action":"restore","target":"Visible"}]), true));
    d.tick(0, &store, &mut driver);
    let id = d.waiting_id().unwrap();
    d.decide(&id, true).unwrap();
    match i {
      0 => driver.generation += 1,
      1 => store.cue_direct_chats.last_mut().unwrap().messages[0].content = "changed".into(),
      _ => store.accounts[0].auth_updated_at_ms += 1,
    }
    assert!(!d.tick(0, &store, &mut driver));
    assert!(driver.calls.is_empty());
  }
}

#[test]
fn expiry_stop_and_reenable_discard_everything_including_late_confirmations() {
  let (mut d, mut driver, mut store, a, b) = setup();
  let steps = json!([{"action":"replace","target":"draft","text":"test"}]);
  assert!(queue(&mut d, &mut store, &a, steps.clone(), false));
  d.tick(0, &store, &mut driver);
  let expired = d.waiting_id().unwrap();
  d.queue.front_mut().unwrap().review.as_mut().unwrap().expires = Instant::now();
  assert!(d.decide(&expired, true).is_err());
  for user in [&a,&b] { assert!(queue(&mut d, &mut store, user, steps.clone(), false)); }
  d.tick(0, &store, &mut driver);
  let late = d.waiting_id().unwrap();
  d.decide(&late, true).unwrap();
  d.stop();
  assert!(!d.enabled && d.queue.is_empty() && d.turns.is_empty());
  d.enabled = true;
  assert!(queue(&mut d, &mut store, &a, steps, false));
  assert!(!d.tick(0, &store, &mut driver));
  assert!(d.decide(&late, true).is_err());
  assert!(driver.calls.is_empty());
}

#[test]
fn fail_closed_before_any_action_on_unsupported_effects_or_unverified_targets() {
  let (mut d, mut driver, mut store, a, _) = setup();
  for operation in ["send_message","send_file","delete","overwrite","pay","change_permissions",
      "shell","eval","click","type","unknown"] {
    assert!(!queue(&mut d, &mut store, &a, json!([
      {"action":"focus","target":"app"},{"action":operation,"target":"app"}
    ]), false));
  }
  assert!(queue(&mut d, &mut store, &a, json!([
    {"action":"focus","target":"app"},{"action":"restore","target":"unknown"}
  ]), false));
  assert!(!d.tick(0, &store, &mut driver));
  assert!(driver.calls.is_empty());
}
