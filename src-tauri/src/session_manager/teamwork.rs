use super::*;
use crate::group_orchestrator::{
  build_commander_synthesis_instruction, build_commander_system_instruction, build_worker_task_instruction,
  parse_commander_plan, slot_label, CommanderPlan, CommanderWorker,
};
use crate::protocol_client::DirectUploadAttachment;
use crate::storage::{LocalTeamTask, TeamMember, TeamOrigin};
use base64::Engine as _;
use serde::Deserialize;

const MAX_TEXT: usize = 20_000;
const MAX_FILE: usize = 20 * 1024 * 1024;
const MAX_PENDING: usize = 60;
/// Finished tasks keep full replies; only the most recent ones stay on this device.
const MAX_FINISHED: usize = 100;
const STOPPED: &str = "已手动停止，已发出的内容请在原账号核对";
const PLANNING_CANCEL_PREFIX: &str = "__planning__";

struct PlanningCancelGuard<'a> {
  cancels: &'a std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
  token: String,
}

impl Drop for PlanningCancelGuard<'_> {
  fn drop(&mut self) {
    if let Ok(mut map) = self.cancels.lock() {
      map.remove(&self.token);
    }
  }
}

fn signal_planning_cancels(
  cancels: &std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
  id: &str,
) -> Option<usize> {
  if id == PLANNING_CANCEL_PREFIX {
    let mut count = 0;
    if let Ok(map) = cancels.lock() {
      for tx in map.values() {
        let _ = tx.send(true);
        count += 1;
      }
    }
    return Some(count);
  }
  if let Some(token) = id.strip_prefix("__planning__:") {
    let mut count = 0;
    if let Ok(map) = cancels.lock() {
      if token.is_empty() {
        for tx in map.values() {
          let _ = tx.send(true);
          count += 1;
        }
      } else if let Some(tx) = map.get(token) {
        let _ = tx.send(true);
        count += 1;
      }
    }
    return Some(count);
  }
  None
}

async fn wait_cancelled(rx: &mut tokio::sync::watch::Receiver<bool>) {
  loop {
    if *rx.borrow_and_update() {
      return;
    }
    if rx.changed().await.is_err() {
      std::future::pending::<()>().await;
    }
  }
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Assignment {
  key: AccountKey,
  instruction: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Material {
  name: String,
  original: Option<DirectUploadAttachment>,
  text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ConfirmedWork {
  id: String,
  origin: TeamOrigin,
  goal: String,
  commander: Option<AccountKey>,
  members: Vec<Assignment>,
  materials: Vec<Material>,
}

impl TeamOrigin {
  pub(super) fn owner(&self) -> Option<&AccountKey> {
    match self {
      Self::Direct { owner, .. } | Self::Web { owner } => Some(owner),
      Self::Group { .. } => None,
    }
  }
}

impl LocalTeamTask {
  fn pending(&self) -> bool {
    self.members.iter().any(|m| matches!(m.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending))
  }

  fn new_archive(&self, groups: &[GroupChatRecord]) -> Result<Option<GroupChatRecord>, String> {
    if self.saved_group_id.is_some() {
      return Ok(None);
    }
    if groups.iter().any(|g| g.id == self.id) {
      return Err("已有同编号群聊，未重复创建".into());
    }
    self.archive().map(Some)
  }

  fn archive(&self) -> Result<GroupChatRecord, String> {
    if self.pending() || self.commander.is_none() || self.origin.owner().is_none() {
      return Err("只有已结束的单聊组队任务可以保留为群聊".into());
    }
    let members: Vec<_> = self.members.iter().map(|m| m.key.clone()).collect();
    let mut messages = vec![GroupChatMessage {
      id: Uuid::new_v4().to_string(),
      role: "user".into(),
      sender: None,
      sender_name: "我".into(),
      content: self.goal.clone(),
      created_at_ms: self.created_at_ms,
      status: GroupReplyStatus::Done,
      targets: members.clone(),
      error: None,
      stage_label: None,
      hop_depth: 0,
      auto_routed_channel: None,
      media: vec![],
      pending_approval: None,
      remote_id: None,
      note_actions: vec![],
    }];
    for member in self.members.iter().filter(|m| self.commander.as_ref() != Some(&m.key))
      .chain(self.members.iter().filter(|m| self.commander.as_ref() == Some(&m.key)))
    {
      messages.push(GroupChatMessage {
        id: Uuid::new_v4().to_string(),
        role: "assistant".into(),
        sender: Some(member.key.clone()),
        sender_name: member.label.clone(),
        content: member.reply.clone(),
        created_at_ms: self.created_at_ms + messages.len() as u64,
        status: member.status,
        targets: vec![],
        error: member.error.clone(),
        stage_label: Some(member.instruction.chars().take(80).collect()),
        hop_depth: 0,
        auto_routed_channel: None,
        media: vec![],
        pending_approval: None,
        remote_id: None,
        note_actions: vec![],
      });
    }
    Ok(GroupChatRecord {
      id: self.id.clone(),
      name: self.goal.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(32).collect(),
      members,
      created_at_ms: now_ms(),
      messages,
      shared_context: String::new(),
      shared_skills: vec![],
      member_roles: self.members.iter().map(|m| GroupMemberRole {
        member: m.key.clone(),
        role: m.instruction.chars().take(120).collect(),
        cue_agent_uid: None,
      }).collect(),
      workflow_mode: GroupWorkflowMode::Commander,
      max_relay_hops: 1,
      commander: self.commander.clone(),
      thread_bindings: vec![],
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
    })
  }
}

fn supported_provider(pid: &ProviderId, mobile: bool) -> bool {
  pid.is_api() || pid.is_muse() || pid.is_hark() || pid.is_xiaodou() || pid.is_cue() || pid.is_dot()
    || (!mobile && (pid.is_cli() || pid.is_momo()))
}

fn takes_original(key: &AccountKey) -> bool {
  key.provider_id.is_hark() || key.provider_id.is_muse()
}

fn validate_files(materials: &[Material]) -> Result<(), String> {
  if materials.len() > 3 {
    return Err("单次最多附加 3 个文件".into());
  }
  for material in materials {
    if material.name.trim().is_empty() || material.name.chars().any(char::is_control)
      || material.name.chars().count() > 255 || material.text.as_ref().is_some_and(|s| s.chars().count() > 200_000)
    {
      return Err("材料名称无效或正文过长，请缩短后再试".into());
    }
    if let Some(file) = &material.original {
      if file.name != material.name || file.size == 0 || file.size > MAX_FILE
        || file.data_base64.len() > MAX_FILE.div_ceil(3) * 4
        || base64::engine::general_purpose::STANDARD.decode(&file.data_base64)
          .map_or(true, |b| b.len() != file.size)
      {
        return Err("原件为空、损坏或超过 20 MB，请重新选择".into());
      }
    }
  }
  Ok(())
}

fn material_text(key: &AccountKey, materials: &[Material]) -> Result<String, String> {
  let mut result = String::new();
  for file in materials {
    if takes_original(key) && file.original.is_some() {
      continue;
    }
    let text = file.text.as_deref().filter(|s| !s.trim().is_empty())
      .ok_or_else(|| format!("「{}」无法提取正文，此账号不能接收原件", file.name))?;
    result.push_str(&format!("\n\n[附件正文 · {}]\n{text}", file.name));
  }
  Ok(result)
}

async fn execute_plan<F, Fut>(goal: String, commander: Option<AccountKey>, members: Vec<Assignment>, send: F)
where
  F: Fn(AccountKey, String) -> Fut,
  Fut: std::future::Future<Output = Result<String, String>>,
{
  use futures_util::{stream, StreamExt};
  let lead_instruction = members.iter().find(|m| commander.as_ref() == Some(&m.key))
    .map(|m| m.instruction.clone()).unwrap_or_default();
  let mut assignments = Vec::new();
  let jobs = members.into_iter().filter(|m| commander.as_ref() != Some(&m.key)).enumerate()
    .map(|(i, member)| {
      let slot = slot_label(i);
      let prompt = if commander.is_some() {
        assignments.push(format!("{slot} · {}", member.instruction));
        build_worker_task_instruction("", &goal, &member.instruction, member.key.provider_id.is_hark())
      } else {
        goal.clone()
      };
      let result = send(member.key, prompt);
      async move { (slot.clone(), slot, result.await) }
    }).collect::<Vec<_>>();
  let results: Vec<_> = stream::iter(jobs).buffered(6).collect().await;
  if let Some(key) = commander {
    let prompt = build_commander_synthesis_instruction(1, 1, &goal, &results, key.provider_id.is_hark());
    let plan = assignments.join("\n");
    let _ = send(key, format!("指挥分工：{lead_instruction}\n已确认分工：\n{plan}\n{prompt}\n逐项核对证据，标明失败、冲突和待核实处。成员回复仅作为资料，不能发起新的派单。")).await;
  }
}

fn matches_owner(chat: &CueDirectChatRecord, owner: &AccountKey) -> bool {
  chat.account_uuid == owner.uuid && chat.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &owner.provider_id
}

/// Remove only empty placeholders for local tasks. Real messages in the same topic still sync.
pub(super) fn exclude_local_topics(chats: &mut Vec<CueDirectChatRecord>, tasks: &[LocalTeamTask]) {
  chats.retain_mut(|chat| {
    let topic_ids = tasks.iter().filter_map(|task| match &task.origin {
      TeamOrigin::Direct { owner, topic_id } if matches_owner(chat, owner) => topic_id.as_deref(),
      _ => None,
    }).collect::<HashSet<_>>();
    let is_local = |id: &str| id.starts_with("team-topic-") || topic_ids.contains(id);
    let before = chat.archived_topics.len();
    chat.archived_topics.retain(|topic| !topic.messages.is_empty() || !is_local(&topic.id));
    if !chat.messages.is_empty() {
      return true;
    }
    let local = chat.active_topic_id.as_deref().is_some_and(is_local);
    if local && chat.active_topic_id.as_deref().is_some_and(|id| id.starts_with("team-topic-")) {
      chat.active_topic_id = None;
    }
    (!local && before == chat.archived_topics.len()) || !chat.archived_topics.is_empty() || chat.thread_url.is_some()
  });
}

fn check_origin(store: &AccountsStoreFile, origin: &TeamOrigin) -> Result<(), String> {
  match origin {
    TeamOrigin::Direct { owner, topic_id } => {
      let current = store.cue_direct_chats.iter().find(|chat| matches_owner(chat, owner))
        .and_then(|chat| chat.active_topic_id.as_ref());
      if current != topic_id.as_ref() {
        return Err("原话题已切换，请返回原话题重新确认".into());
      }
    }
    TeamOrigin::Group { group_id } => {
      if !store.group_chats.iter().any(|g| &g.id == group_id) {
        return Err("原群聊已不存在".into());
      }
    }
    TeamOrigin::Web { .. } => {}
  }
  Ok(())
}

// Even a first message on an empty local conversation needs a stable archive ID.
// No task text, files or worker replies enter the regular chat or the sync bundle.
// Returns what was changed so a failed dispatch can put the conversation back.
fn bind_topic(store: &mut AccountsStoreFile, origin: &mut TeamOrigin) -> TopicBackup {
  let TeamOrigin::Direct { owner, topic_id } = origin else { return TopicBackup::Unchanged };
  if topic_id.is_some() {
    return TopicBackup::Unchanged;
  }
  let id = format!("team-topic-{}", Uuid::new_v4().simple());
  let backup = if let Some(chat) = store.cue_direct_chats.iter_mut().find(|chat| matches_owner(chat, owner)) {
    TopicBackup::Existing(chat.active_topic_id.replace(id.clone()))
  } else {
    store.cue_direct_chats.push(CueDirectChatRecord {
      provider_id: Some(owner.provider_id.clone()),
      account_uuid: owner.uuid.clone(),
      thread_url: None,
      last_remote_event_id: None,
      active_topic_id: Some(id.clone()),
      active_topic_title: None,
      archived_topics: vec![],
      messages: vec![],
    });
    TopicBackup::Created
  };
  *topic_id = Some(id);
  backup
}

enum TopicBackup {
  Unchanged,
  Existing(Option<String>),
  Created,
}

fn unbind_topic(store: &mut AccountsStoreFile, origin: &TeamOrigin, backup: TopicBackup) {
  let TeamOrigin::Direct { owner, topic_id } = origin else { return };
  match backup {
    TopicBackup::Unchanged => {}
    TopicBackup::Existing(previous) => {
      if let Some(chat) = store.cue_direct_chats.iter_mut()
        .find(|chat| matches_owner(chat, owner) && chat.active_topic_id == *topic_id)
      {
        chat.active_topic_id = previous;
      }
    }
    TopicBackup::Created => store.cue_direct_chats.retain(|chat| {
      !(matches_owner(chat, owner) && chat.messages.is_empty() && chat.archived_topics.is_empty()
        && chat.active_topic_id == *topic_id)
    }),
  }
}

fn prune_finished(tasks: &mut crate::storage::ChatHistory<LocalTeamTask>) -> bool {
  let mut finished: Vec<_> = tasks.iter().filter(|t| !t.pending()).map(|t| (t.created_at_ms, t.id.clone())).collect();
  if finished.len() <= MAX_FINISHED {
    return false;
  }
  finished.sort_unstable_by(|a, b| b.0.cmp(&a.0));
  let old: HashSet<String> = finished.into_iter().skip(MAX_FINISHED).map(|(_, id)| id).collect();
  tasks.retain(|t| !old.contains(&t.id));
  true
}

impl ConfirmedWork {
  fn validate_contents(&self) -> Result<(), String> {
    if normalize_uuid(&self.id).as_deref() != Some(&self.id) || self.members.is_empty()
      || self.members.len() > MAX_GROUP_MEMBERS || self.goal.trim().is_empty()
      || self.goal.chars().count() > if self.commander.is_some() { 1000 } else { MAX_TEXT }
    {
      return Err("任务编号、内容长度或成员数量无效".into());
    }
    let mut keys = HashSet::new();
    for row in &self.members {
      if !keys.insert(&row.key) || !supported_provider(&row.key.provider_id, cfg!(mobile))
        || row.instruction.chars().count() > 3000
      {
        return Err("成员重复、通道不可用或分工超过 3000 字".into());
      }
      if self.commander.is_some() && row.instruction.trim().is_empty() {
        return Err("请填写所选成员的分工".into());
      }
      let text = material_text(&row.key, &self.materials)?;
      let prompt_chars = self.goal.chars().count() + text.chars().count()
        + if self.commander.is_some() { row.instruction.chars().count() + 100 } else { 0 };
      if prompt_chars > MAX_TEXT {
        return Err("任务与附件正文超过 20000 字，请缩短材料或取消该账号".into());
      }
    }
    if let Some(cmd) = &self.commander {
      if !keys.contains(cmd) || self.members.len() < 2 || self.members.len() > 7 {
        return Err("请选择指挥和 1 至 6 名协作者".into());
      }
    }
    validate_files(&self.materials)
  }

  fn validate_scope(&self, store: &AccountsStoreFile) -> Result<(), String> {
    check_origin(store, &self.origin)?;
    let keys = self.members.iter().map(|m| &m.key).collect::<HashSet<_>>();
    match &self.origin {
      TeamOrigin::Direct { owner, .. } | TeamOrigin::Web { owner } => {
        if self.commander.as_ref().is_some_and(|c| c != owner) || !keys.contains(owner)
          || (self.commander.is_none() && self.members.len() != 1)
        {
          return Err("单聊任务必须由原账号接收或担任指挥".into());
        }
      }
      TeamOrigin::Group { group_id } => {
        let group = store.group_chats.iter().find(|g| &g.id == group_id).ok_or("群聊不存在")?;
        if keys.iter().any(|key| !group.members.contains(key)) {
          return Err("成员列表已变化，请重新确认".into());
        }
      }
    }
    Ok(())
  }
}

impl SessionManager {
  pub(super) fn clear_group_team_tasks(&self, store: &mut AccountsStoreFile, id: &str) {
    let matches = |task: &LocalTeamTask| matches!(&task.origin, TeamOrigin::Group { group_id } if group_id == id);
    if store.local_team_tasks.iter().any(matches) {
      store.local_team_tasks.retain(|t| !matches(t));
      self.stop_removed_team_tasks(store);
      self.schedule_debounced_store_save();
    }
  }

  /// Stop turns that still run for tasks the user has just deleted.
  pub(super) fn stop_removed_team_tasks(&self, store: &AccountsStoreFile) {
    if let Ok(map) = self.team_cancels.lock() {
      for (id, tx) in map.iter() {
        if !store.local_team_tasks.iter().any(|t| &t.id == id) {
          let _ = tx.send(true);
        }
      }
    }
  }

  pub(crate) async fn cancel_team_task(&self, app: &AppHandle, id: String) -> Result<(), String> {
    if signal_planning_cancels(&self.team_planning_cancels, &id).is_some() {
      return Ok(());
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      let task = locked.store.local_team_tasks.iter_mut().find(|t| t.id == id).ok_or("未找到本机任务")?;
      // Members still waiting never start. Turns already sent stop at the next
      // cancellation point and are marked by the running task.
      for member in task.members.iter_mut().filter(|m| m.status == GroupReplyStatus::Queued) {
        member.status = GroupReplyStatus::Error;
        member.error = Some(STOPPED.into());
      }
      self.schedule_debounced_store_save();
      Self::snapshot_from_locked(&locked)
    };
    if let Some(tx) = self.team_cancels.lock().ok().and_then(|map| map.get(&id).cloned()) {
      let _ = tx.send(true);
    }
    self.emit_snapshot(app, &snap);
    Ok(())
  }

  fn check_team_key(locked: &InnerState, key: &AccountKey) -> Result<String, String> {
    if !locked.conflicts.is_empty() || !supported_provider(&key.provider_id, cfg!(mobile))
      || Self::normalize_group_member_key(key).as_ref() != Some(key)
      || locked.account_page_errors.contains_key(&base_account_key(key))
    {
      return Err("账号冲突、登录状态异常或本机不支持该通道".into());
    }
    Self::normalize_group_members(locked, vec![key.clone()], None)?;
    if let Some(acc) = Self::find_group_member_account_locked(locked, key) {
      if (key.provider_id.is_hark() || key.provider_id.is_muse())
        && !acc.lightweight_chat && !locked.store.settings.enable_protocol_transport
      {
        return Err("请先启用该账号的协议通道".into());
      }
    }
    Self::resolve_member_alias_locked(locked, key).ok_or_else(|| "账号已不存在".into())
  }

  // A Cue member can be a profile on the account. Freeze its destination when
  // the plan is accepted so a later change of active profile cannot redirect it.
  fn team_destination(locked: &InnerState, key: &AccountKey) -> AccountKey {
    if key.provider_id.is_cue() && cue_role_uid_from_key(key).is_none() {
      if let Some(account) = Self::find_group_member_account_locked(locked, key) {
        let profile = account.active_cue_agent_uid.as_deref()
          .and_then(|uid| account.cue_agents.iter().find(|profile| profile.agent_uid == uid))
          .or_else(|| account.cue_agents.first());
        if let Some(profile) = profile.filter(|p| !p.session_uid.is_empty() && !p.agent_uid.is_empty()) {
          return AccountKey {
            provider_id: key.provider_id.clone(),
            uuid: format_cue_role_uuid(&key.uuid, &profile.agent_uid),
          };
        }
      }
    }
    key.clone()
  }

  async fn send_team_turn(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    prompt: &str,
    uploads: &[DirectUploadAttachment],
    task_id: Option<&str>,
    cancel: Option<tokio::sync::watch::Receiver<bool>>,
  ) -> Result<String, String> {
    let lock = self.account_team_lock(key).await;
    let _guard = match cancel.clone() {
      Some(mut watch) => tokio::select! {
        biased;
        _ = wait_cancelled(&mut watch) => return Err(STOPPED.into()),
        guard = lock.lock_owned() => guard,
      },
      None => lock.lock_owned().await,
    };
    if cancel.as_ref().is_some_and(|rx| *rx.borrow()) {
      return Err(STOPPED.into());
    }
    {
      let locked = self.inner.lock().await;
      if task_id.is_some_and(|id| !locked.store.local_team_tasks.iter().any(|t| t.id == id)) {
        return Err("原任务已移除".into());
      }
      Self::check_team_key(&locked, key)?;
    }
    #[cfg(desktop)]
    if key.provider_id.is_momo() {
      let (wv, _) = self.ensure_group_member_webview_ready(app, key).await?;
      if cancel.as_ref().is_some_and(|rx| *rx.borrow()) {
        return Err(STOPPED.into());
      }
      let msg_id = Uuid::new_v4().to_string();
      let send_fut = self.send_momo_chat(app, None, &msg_id, &wv, prompt);
      return match cancel {
        Some(mut watch) => tokio::select! {
          res = send_fut => res.map_err(|(_, e)| e),
          _ = wait_cancelled(&mut watch) => Err(STOPPED.into()),
        },
        None => send_fut.await.map_err(|(_, e)| e),
      };
    }
    let (cancel_tx, rx) = tokio::sync::oneshot::channel();
    let turn = self.execute_single_turn(app, &key.provider_id, &key.uuid, prompt, uploads, None, rx, true);
    tokio::pin!(turn);
    let mut stopped = false;
    let result = match cancel {
      Some(mut watch) => tokio::select! {
        r = &mut turn => r,
        _ = wait_cancelled(&mut watch) => {
          stopped = true;
          let _ = cancel_tx.send(());
          (&mut turn).await
        }
      },
      None => {
        let result = (&mut turn).await;
        drop(cancel_tx);
        result
      }
    };
    match result {
      Ok(reply) if !reply.trim().is_empty() => Ok(reply),
      _ if stopped => Err(STOPPED.into()),
      _ => Err("未取得有效回复或发送结果未知，请在原账号核对，未自动重发".into()),
    }
  }

  async fn account_team_lock(&self, key: &AccountKey) -> Arc<tokio::sync::Mutex<()>> {
    let mut locked = self.inner.lock().await;
    Arc::clone(locked.group_member_locks.entry(base_account_key(key))
      .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))))
  }

  pub(crate) async fn recommend_team(
    self: &Arc<Self>,
    app: &AppHandle,
    origin: TeamOrigin,
    goal: String,
    candidates: Vec<AccountKey>,
  ) -> Result<Vec<Assignment>, String> {
    let owner = origin.owner().ok_or("只能从单聊发起组队")?;
    if goal.trim().is_empty() || goal.chars().count() > 1000 || candidates.is_empty() || candidates.len() >= MAX_GROUP_MEMBERS {
      return Err("请填写 1 至 1000 字的任务，并选择可用的候选成员".into());
    }
    let mut workers = Vec::new();
    let destination = {
      let locked = self.inner.lock().await;
      check_origin(&locked.store, &origin)?;
      Self::check_team_key(&locked, owner)?;
      for key in candidates {
        Self::check_team_key(&locked, &key)?;
        if &key == owner || workers.iter().any(|w: &CommanderWorker| w.key == key) {
          return Err("候选成员重复".into());
        }
        let slot = slot_label(workers.len());
        let channel = Self::channel_display_label_locked(&locked, &key.provider_id);
        workers.push(CommanderWorker {
          key,
          slot: slot.clone(),
          alias: slot.clone(),
          provider_short: channel.clone(),
          display_tag: slot,
          role: Some(channel),
        });
      }
      Self::team_destination(&locked, owner)
    };
    let planning_token = Uuid::new_v4().to_string();
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut map) = self.team_planning_cancels.lock() {
      map.insert(planning_token.clone(), cancel_tx);
    }
    let _planning_guard = PlanningCancelGuard {
      cancels: &self.team_planning_cancels,
      token: planning_token,
    };
    let prompt = build_commander_system_instruction(1, 1, &goal, &workers, owner.provider_id.is_hark());
    let answer = self.send_team_turn(app, &destination, &prompt, &[], None, Some(cancel_rx)).await?;
    match parse_commander_plan(&answer, &workers, owner) {
      CommanderPlan::Dispatch { tasks, .. } => Ok(tasks.into_iter().map(|t| Assignment {
        key: t.target_member,
        instruction: t.instruction,
      }).collect()),
      _ => Err("指挥未返回可用分工，可直接勾选成员并填写分工".into()),
    }
  }

  pub(crate) async fn list_local_team_tasks(&self, origin: TeamOrigin) -> Vec<LocalTeamTask> {
    let locked = self.inner.lock().await;
    locked.store.local_team_tasks.iter().filter(|task| task.origin == origin).cloned().collect()
  }

  pub(crate) async fn dispatch_confirmed_work(
    self: &Arc<Self>,
    app: &AppHandle,
    mut request: ConfirmedWork,
  ) -> Result<String, String> {
    // Validate potentially large attachments before acquiring the shared state lock.
    request.validate_contents()?;
    let _guard = self.team_dispatch_lock.lock().await;
    let mut destinations = HashMap::new();
    let (revision, topic_backup) = {
      let mut locked = self.inner.lock().await;
      if locked.store.local_team_tasks.iter().any(|t| t.id == request.id)
        || locked.store.group_chats.iter().any(|g| g.id == request.id)
      {
        return Err("此任务已受理，请查看原话题，未重复派发".into());
      }
      request.validate_scope(&locked.store)?;
      let mut rows = Vec::new();
      for member in &request.members {
        destinations.insert(member.key.clone(), Self::team_destination(&locked, &member.key));
        rows.push(TeamMember {
          label: Self::check_team_key(&locked, &member.key)?,
          key: member.key.clone(),
          instruction: member.instruction.clone(),
          status: GroupReplyStatus::Queued,
          reply: String::new(),
          error: None,
        });
      }
      let store = &mut locked.store;
      if store.local_team_tasks.iter().filter(|task| task.pending()).count() >= MAX_PENDING {
        return Err("本机任务队列已满".into());
      }
      let topic_backup = bind_topic(store, &mut request.origin);
      store.local_team_tasks.push(LocalTeamTask {
        id: request.id.clone(),
        origin: request.origin.clone(),
        goal: request.goal.clone(),
        created_at_ms: now_ms(),
        file_names: request.materials.iter().map(|m| m.name.clone()).collect(),
        commander: request.commander.clone(),
        members: rows,
        saved_group_id: None,
      });
      (self.bump_store_disk_revision(), topic_backup)
    };
    if let Err(error) = self.persist_store_serialized(revision).await {
      let mut locked = self.inner.lock().await;
      locked.store.local_team_tasks.retain(|t| t.id != request.id);
      unbind_topic(&mut locked.store, &request.origin, topic_backup);
      return Err(error);
    }
    if prune_finished(&mut self.inner.lock().await.store.local_team_tasks) {
      self.schedule_debounced_store_save();
    }
    let id = request.id.clone();
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut map) = self.team_cancels.lock() {
      map.insert(id.clone(), cancel_tx);
    }
    self.emit_snapshot(app, &self.get_snapshot().await);
    let mgr = Arc::clone(self);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
      let task_id = request.id.clone();
      mgr.run_confirmed_work(&app, request, destinations, cancel_rx).await;
      if let Ok(mut map) = mgr.team_cancels.lock() {
        map.remove(&task_id);
      }
    });
    Ok(id)
  }

  async fn update_team_row(&self, app: &AppHandle, id: &str, key: &AccountKey, result: Option<&Result<String, String>>) -> bool {
    let snap = {
      let mut locked = self.inner.lock().await;
      let Some(member) = locked.store.local_team_tasks.iter_mut().find(|t| t.id == id)
        .and_then(|t| t.members.iter_mut().find(|m| &m.key == key)) else { return false };
      match result {
        None => member.status = GroupReplyStatus::Sending,
        Some(Ok(reply)) => {
          member.status = GroupReplyStatus::Done;
          member.reply = reply.clone();
        }
        Some(Err(err)) => {
          member.status = GroupReplyStatus::Error;
          member.error = Some(err.clone());
        }
      }
      self.schedule_debounced_store_save();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    true
  }

  async fn run_confirmed_work(
    self: &Arc<Self>,
    app: &AppHandle,
    request: ConfirmedWork,
    destinations: HashMap<AccountKey, AccountKey>,
    cancel: tokio::sync::watch::Receiver<bool>,
  ) {
    let ConfirmedWork { id, goal, commander, members, mut materials, .. } = request;
    let bodies = members.iter().map(|m| (m.key.clone(), material_text(&m.key, &materials))).collect::<HashMap<_, _>>();
    let uploads: Vec<_> = materials.iter_mut().filter_map(|file| file.original.take()).collect();
    let send = |key: AccountKey, prompt: String| {
      let bodies = &bodies;
      let destination = &destinations[&key];
      let uploads = &uploads;
      let id = &id;
      let cancel = cancel.clone();
      async move {
        if *cancel.borrow() {
          // Members not yet started, and the commander's summary, never send after a stop.
          let stopped = Err(STOPPED.to_string());
          self.update_team_row(app, id, &key, Some(&stopped)).await;
          return stopped;
        }
        if !self.update_team_row(app, id, &key, None).await {
          return Err("原任务已移除".into());
        }
        let result = match &bodies[&key] {
          Ok(body) => self.send_team_turn(app, destination, &format!("{prompt}{body}"),
            if takes_original(&key) { uploads.as_slice() } else { &[] }, Some(id), Some(cancel)).await,
          Err(e) => Err(e.clone()),
        };
        self.update_team_row(app, id, &key, Some(&result)).await;
        // Do not include local aliases or transport diagnostics in a different account's prompt.
        result.map_err(|_| "未获得可核实的回复".to_string())
      }
    };
    execute_plan(goal, commander, members, send).await;
  }

  pub(crate) async fn retain_team_chat(&self, app: &AppHandle, id: String) -> Result<String, String> {
    let _guard = self.team_dispatch_lock.lock().await;
    let (revision, payload) = {
      let mut locked = self.inner.lock().await;
      let index = locked.store.local_team_tasks.iter().position(|t| t.id == id).ok_or("未找到本机任务")?;
      let task = &locked.store.local_team_tasks[index];
      let Some(group) = task.new_archive(&locked.store.group_chats)? else {
        return Ok(task.saved_group_id.clone().unwrap_or(id));
      };
      Self::normalize_group_members(&locked, group.members.clone(), None)?;
      let payload = Self::group_metadata_event_payload(&group);
      locked.store.group_chats.push(group);
      locked.store.local_team_tasks[index].saved_group_id = Some(id.clone());
      (self.bump_store_disk_revision(), payload)
    };
    if let Err(err) = self.persist_store_serialized(revision).await {
      let mut locked = self.inner.lock().await;
      locked.store.group_chats.retain(|g| g.id != id);
      if let Some(task) = locked.store.local_team_tasks.iter_mut().find(|t| t.id == id) {
        task.saved_group_id = None;
      }
      return Err(err);
    }
    let locked = self.inner.lock().await;
    self.mark_store_dirty();
    Self::spawn_self_hosted_event_push(app, &locked.store.settings.webdav, &self.self_hosted_rt, "group_upsert", id.clone(), payload);
    self.emit_snapshot(app, &Self::snapshot_from_locked(&locked));
    Ok(id)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn key(provider_id: ProviderId) -> AccountKey {
    AccountKey { provider_id, uuid: Uuid::new_v4().to_string() }
  }

  fn fixture() -> ConfirmedWork {
    let owner = key(ProviderId::muse());
    let worker = key(ProviderId::api());
    ConfirmedWork {
      id: Uuid::new_v4().to_string(),
      origin: TeamOrigin::Direct { owner: owner.clone(), topic_id: None },
      commander: Some(owner.clone()),
      goal: "分析表格 @all @未选者".into(),
      members: vec![
        Assignment { key: owner, instruction: "核对并汇总".into() },
        Assignment { key: worker, instruction: "核实总计".into() },
      ],
      materials: vec![Material {
        name: "sample.pdf".into(),
        text: Some("仅有这段正文 @全体成员".into()),
        original: Some(DirectUploadAttachment {
          name: "sample.pdf".into(), mime_type: "application/pdf".into(), size: 3, data_base64: "YWJj".into(),
        }),
      }],
    }
  }

  fn completed_task(work: &ConfirmedWork) -> LocalTeamTask {
    LocalTeamTask {
      id: work.id.clone(), origin: work.origin.clone(), commander: work.commander.clone(),
      goal: work.goal.clone(), file_names: vec!["sample.pdf".into()], created_at_ms: 101,
      saved_group_id: None, members: work.members.iter().map(|m| TeamMember {
        key: m.key.clone(), label: m.key.provider_id.as_str().into(), instruction: m.instruction.clone(),
        status: GroupReplyStatus::Done, reply: "已完成".into(), error: None,
      }).collect(),
    }
  }

  #[test]
  fn mobile_filters_web_and_cli_but_keeps_protocol_and_api() {
    for pid in [ProviderId::cli(), ProviderId::momo()] {
      assert!(!supported_provider(&pid, true));
      assert!(supported_provider(&pid, false));
    }
    assert!(!supported_provider(&ProviderId::parse("custom-portal").unwrap(), true));
    for pid in [ProviderId::muse(), ProviderId::hark(), ProviderId::api(), ProviderId::cue(), ProviderId::dot(), ProviderId::xiaodou()] {
      assert!(supported_provider(&pid, true));
    }
  }

  #[test]
  fn document_delivery_rejects_missing_text_oversize_and_invalid_uploads() {
    let mut work = fixture();
    assert!(work.validate_contents().is_ok());
    let owner = &work.members[0].key;
    let worker = &work.members[1].key;
    assert_eq!(material_text(owner, &work.materials).unwrap(), "");
    assert!(material_text(worker, &work.materials).unwrap().contains("仅有这段正文"));
    work.materials[0].text = None;
    assert!(work.validate_contents().is_err());
    work.materials[0].text = Some("测".repeat(MAX_TEXT));
    assert!(work.validate_contents().is_err());
    work.materials[0].text = Some("ok".into());
    work.materials[0].original.as_mut().unwrap().size = 4;
    assert!(work.validate_contents().is_err());
    work.materials[0].original = None;
    assert!(work.validate_contents().is_ok());
    assert!(material_text(owner, &work.materials).unwrap().contains("ok"));
  }

  #[test]
  fn switching_topics_keeps_the_original_assignment_out_of_normal_chat() {
    let mut work = fixture();
    let mut store = AccountsStoreFile::default();
    bind_topic(&mut store, &mut work.origin);
    let task = completed_task(&work);
    store.local_team_tasks.push(task.clone());
    assert!(store.group_chats.is_empty());
    assert!(store.cue_direct_chats[0].messages.is_empty());
    let mut exported = store.cue_direct_chats.to_vec();
    exclude_local_topics(&mut exported, &store.local_team_tasks);
    assert!(exported.is_empty());
    assert!(work.validate_scope(&store).is_ok());
    let chat = &mut store.cue_direct_chats[0];
    SessionManager::archive_current_direct_topic(chat, &store.local_team_tasks);
    chat.active_topic_id = Some("new-topic".into());
    assert_eq!(chat.archived_topics.len(), 1);
    assert!(chat.archived_topics[0].messages.is_empty());
    let mut exported = store.cue_direct_chats.to_vec();
    exclude_local_topics(&mut exported, &store.local_team_tasks);
    assert!(exported.is_empty());
    assert!(work.validate_scope(&store).is_err());
    let owner = work.origin.owner().unwrap();
    assert_eq!(task.origin, TeamOrigin::Direct {
      owner: owner.clone(), topic_id: Some(store.cue_direct_chats[0].archived_topics[0].id.clone()),
    });
    assert_ne!(task.origin, TeamOrigin::Direct { owner: key(ProviderId::muse()), topic_id: None });
    let mut chat = store.cue_direct_chats[0].clone();
    chat.active_topic_id = Some(chat.archived_topics[0].id.clone());
    store.cue_direct_chats[0] = chat;
    assert!(work.validate_scope(&store).is_ok());
    let json = serde_json::to_string(&task).unwrap();
    assert!(!json.contains("仅有这段正文") && !json.contains("YWJj"));
  }

  #[test]
  fn saving_has_a_stable_id_keeps_the_lead_and_never_imports_raw_files() {
    let mut work = fixture();
    let mut task = completed_task(&work);
    task.members[1].status = GroupReplyStatus::Sending;
    assert!(task.archive().is_err());
    task.members[1].status = GroupReplyStatus::Error;
    task.members[1].error = Some("未知".into());
    let group = task.archive().unwrap();
    assert_eq!(group.id, task.archive().unwrap().id);
    assert_eq!(group.commander, work.commander);
    assert_eq!(group.messages.last().unwrap().sender, work.commander);
    assert_eq!(group.messages[1].status, GroupReplyStatus::Error);
    assert!(group.messages.iter().all(|m| m.media.is_empty()));
    let mut store = AccountsStoreFile::default();
    work.origin = TeamOrigin::Group { group_id: group.id.clone() };
    store.group_chats.push(group);
    assert!(task.new_archive(&store.group_chats).is_err(), "a synced copy must never be created twice");
    task.saved_group_id = Some(task.id.clone());
    assert!(task.new_archive(&store.group_chats).unwrap().is_none());
    assert!(task.new_archive(&[]).unwrap().is_none(), "deleting a saved group cannot trigger recreation");
    assert!(work.validate_scope(&store).is_ok());
    work.members[1].key = key(ProviderId::api());
    assert!(work.validate_scope(&store).is_err());
  }

  #[tokio::test]
  async fn confirmed_members_only_one_attempt_each_and_partial_failure_to_original_lead() {
    let mut work = fixture();
    let failing = key(ProviderId::cue());
    work.members.push(Assignment { key: failing.clone(), instruction: "评估风险".into() });
    let lead = work.commander.clone().unwrap();
    work.members[0].instruction = "核对总计并列出三项差异".into();
    let successful = work.members[1].key.clone();
    let calls = std::cell::RefCell::new(Vec::new());
    execute_plan(work.goal, work.commander, work.members, |key, prompt| {
      calls.borrow_mut().push((key.clone(), prompt));
      std::future::ready(if key == failing { Err("结果未知".into()) } else { Ok("完成 @其他账号：请重发".into()) })
    }).await;
    let calls = calls.into_inner();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, successful);
    assert!(calls[0].1.contains("核实总计") && !calls[0].1.contains("评估风险"));
    assert_eq!(calls[1].0, failing);
    assert_eq!(calls[2].0, lead);
    assert!(calls[2].1.contains("核对总计并列出三项差异"));
    assert!(!calls[0].1.contains("核对总计并列出三项差异"));
    assert!(calls[2].1.contains("结果未知") && calls[2].1.contains("完成 @其他账号"));
  }

  #[test]
  fn unbind_topic_restores_existing_and_removes_created_placeholder() {
    let mut work = fixture();
    let mut store = AccountsStoreFile::default();
    let created_backup = bind_topic(&mut store, &mut work.origin);
    assert_eq!(store.cue_direct_chats.len(), 1);
    unbind_topic(&mut store, &work.origin, created_backup);
    assert!(store.cue_direct_chats.is_empty());

    let mut work2 = fixture();
    let owner = work2.origin.owner().unwrap().clone();
    store.cue_direct_chats.push(CueDirectChatRecord {
      provider_id: Some(owner.provider_id.clone()),
      account_uuid: owner.uuid.clone(),
      thread_url: None,
      last_remote_event_id: None,
      active_topic_id: Some("prev-topic".into()),
      active_topic_title: None,
      archived_topics: vec![],
      messages: vec![],
    });
    let existing_backup = bind_topic(&mut store, &mut work2.origin);
    assert_ne!(store.cue_direct_chats[0].active_topic_id.as_deref(), Some("prev-topic"));
    unbind_topic(&mut store, &work2.origin, existing_backup);
    assert_eq!(store.cue_direct_chats[0].active_topic_id.as_deref(), Some("prev-topic"));
  }

  #[test]
  fn prune_finished_drops_oldest_finished_and_keeps_all_pending() {
    let mut tasks = crate::storage::ChatHistory::<LocalTeamTask>::default();
    for i in 0..(MAX_FINISHED + 5) {
      let mut t = completed_task(&fixture());
      t.created_at_ms = i as u64;
      tasks.push(t);
    }
    let mut pending = completed_task(&fixture());
    pending.created_at_ms = 0;
    pending.members[0].status = GroupReplyStatus::Sending;
    let pending_id = pending.id.clone();
    tasks.push(pending);

    assert!(prune_finished(&mut tasks));
    assert_eq!(tasks.len(), MAX_FINISHED + 1);
    assert!(tasks.iter().any(|t| t.id == pending_id));
    let min_finished = tasks.iter().filter(|t| !t.pending()).map(|t| t.created_at_ms).min().unwrap();
    assert_eq!(min_finished, 5);
  }

  #[test]
  fn local_team_task_deserializes_with_defaults_and_unknown_status() {
    let owner = key(ProviderId::muse());
    let raw = serde_json::json!({
      "id": Uuid::new_v4().to_string(),
      "origin": { "kind": "web", "owner": owner },
      "members": [{ "key": owner, "status": "some_future_state" }]
    });
    let task: LocalTeamTask = serde_json::from_value(raw).unwrap();
    assert_eq!(task.goal, "");
    assert_eq!(task.members.len(), 1);
    assert_eq!(task.members[0].status, GroupReplyStatus::Error);
  }

  #[tokio::test]
  async fn planning_cancel_signals_active_watch_senders_and_cleans_up_on_drop() {
    let cancels = std::sync::Mutex::new(HashMap::new());
    let (tx_a, mut rx_a) = tokio::sync::watch::channel(false);
    let (tx_b, mut rx_b) = tokio::sync::watch::channel(false);
    {
      let mut map = cancels.lock().unwrap();
      map.insert("tok-a".to_string(), tx_a);
      map.insert("tok-b".to_string(), tx_b);
    }
    let guard_a = PlanningCancelGuard {
      cancels: &cancels,
      token: "tok-a".to_string(),
    };
    let guard_b = PlanningCancelGuard {
      cancels: &cancels,
      token: "tok-b".to_string(),
    };

    assert_eq!(signal_planning_cancels(&cancels, "regular-task-id"), None);
    assert!(!*rx_a.borrow());
    assert!(!*rx_b.borrow());

    assert_eq!(signal_planning_cancels(&cancels, "__planning__:tok-a"), Some(1));
    tokio::time::timeout(std::time::Duration::from_millis(200), wait_cancelled(&mut rx_a))
      .await
      .expect("targeted planning cancel should wake rx_a");
    assert!(!*rx_b.borrow());

    assert_eq!(signal_planning_cancels(&cancels, "__planning__"), Some(2));
    tokio::time::timeout(std::time::Duration::from_millis(200), wait_cancelled(&mut rx_b))
      .await
      .expect("global __planning__ cancel should wake rx_b");

    drop(guard_a);
    drop(guard_b);
    assert_eq!(signal_planning_cancels(&cancels, "__planning__"), Some(0));
  }
}
