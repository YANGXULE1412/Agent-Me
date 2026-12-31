use super::*;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct NoteExportBundle {
  pub filename: String,
  pub mime_type: String,
  pub content: String,
}

fn escape_html_text(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len());
  for ch in raw.chars() {
    match ch {
      '&' => out.push_str("&amp;"),
      '<' => out.push_str("&lt;"),
      '>' => out.push_str("&gt;"),
      '"' => out.push_str("&quot;"),
      '\'' => out.push_str("&#39;"),
      _ => out.push(ch),
    }
  }
  out
}

fn format_note_export_bundle(note: &NoteRecord, format: &str) -> Result<NoteExportBundle, String> {
  let safe_stem: String = note
    .title
    .trim()
    .chars()
    .map(|c| match c {
      '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
      _ => c,
    })
    .take(60)
    .collect();
  let stem = if safe_stem.trim().is_empty() {
    "note".to_string()
  } else {
    safe_stem.trim().to_string()
  };

  match format.trim().to_ascii_lowercase().as_str() {
    "md" | "markdown" => {
      let mut md = format!("# {}\n\n", note.title.trim());
      if !note.tags.is_empty() {
        md.push_str(&format!("Tags: {}\n\n", note.tags.join(", ")));
      }
      if let Some(ref src) = note.source_label {
        md.push_str(&format!("Source: {src}\n\n"));
      }
      md.push_str(&note.content);
      Ok(NoteExportBundle {
        filename: format!("{stem}.md"),
        mime_type: "text/markdown; charset=utf-8".to_string(),
        content: md,
      })
    }
    "html" | "print" => {
      let title_esc = escape_html_text(note.title.trim());
      let tags_html = if note.tags.is_empty() {
        String::new()
      } else {
        let pills = note
          .tags
          .iter()
          .map(|t| format!("<span class=\"tag\">#{}</span>", escape_html_text(t)))
          .collect::<Vec<_>>()
          .join(" ");
        format!("<div class=\"tags\">{pills}</div>")
      };
      let source_html = note
        .source_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("<div class=\"source\">来源：{}</div>", escape_html_text(s)))
        .unwrap_or_default();
      let body_esc = escape_html_text(&note.content);
      let html = format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\" />\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n<title>{title_esc}</title>\n<style>\nbody{{font-family:-apple-system,BlinkMacSystemFont,\"Segoe UI\",\"PingFang SC\",sans-serif;max-width:780px;margin:32px auto;padding:0 20px;color:#111827;line-height:1.7;}}\nh1{{font-size:24px;margin:0 0 12px;}}\n.tags{{margin:0 0 10px;display:flex;flex-wrap:wrap;gap:6px;}}\n.tag{{font-size:12px;padding:2px 8px;border-radius:999px;background:#eef2ff;color:#3730a3;}}\n.source{{font-size:12px;color:#6b7280;margin:0 0 16px;}}\npre.body{{white-space:pre-wrap;word-break:break-word;font-family:inherit;font-size:15px;margin:0;}}\n@media print{{body{{margin:0;max-width:none;}}}}\n</style>\n</head>\n<body>\n<h1>{title_esc}</h1>\n{tags_html}\n{source_html}\n<pre class=\"body\">{body_esc}</pre>\n</body>\n</html>\n"
      );
      Ok(NoteExportBundle {
        filename: format!("{stem}.html"),
        mime_type: "text/html; charset=utf-8".to_string(),
        content: html,
      })
    }
    other => Err(format!("不支持的笔记导出格式：{other}")),
  }
}

impl SessionManager {
  pub async fn upsert_note(
    &self,
    app: &AppHandle,
    raw_id: Option<&str>,
    raw_title: &str,
    raw_content: &str,
    raw_tags: Vec<String>,
    pinned: bool,
    raw_source_label: Option<&str>,
  ) -> Result<ManagerSnapshot, String> {
    let trimmed_title: String = raw_title.trim().chars().take(120).collect();
    let content: String = raw_content.trim_end().chars().take(50_000).collect();
    if trimmed_title.is_empty() && content.trim().is_empty() {
      return Err("笔记标题和正文不能同时为空".to_string());
    }
    let title = if trimmed_title.is_empty() {
      content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.trim_start_matches(['#', '-', '*', ' ']).chars().take(36).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未命名笔记".to_string())
    } else {
      trimmed_title
    };

    let mut tags: Vec<String> = Vec::new();
    for raw_tag in raw_tags {
      let clean: String = raw_tag.trim().chars().take(24).collect();
      if !clean.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(&clean)) {
        tags.push(clean);
        if tags.len() >= 10 {
          break;
        }
      }
    }
    let source_label = raw_source_label
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(80).collect::<String>());
    let clean_id = raw_id.map(str::trim).filter(|s| !s.is_empty());
    let now = now_ms();

    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(id_val) = clean_id {
        if let Some(existing) = locked.store.notes.iter_mut().find(|n| n.id == id_val) {
          existing.title = title.clone();
          existing.content = content;
          existing.tags = tags;
          existing.pinned = pinned;
          if source_label.is_some() {
            existing.source_label = source_label;
          }
          existing.updated_at_ms = now;
        } else {
          locked.store.notes.push(NoteRecord {
            id: id_val.to_string(),
            title: title.clone(),
            content,
            tags,
            pinned,
            source_label,
            created_at_ms: now,
            updated_at_ms: now,
          });
        }
      } else {
        locked.store.notes.push(NoteRecord {
          id: Uuid::new_v4().hyphenated().to_string(),
          title: title.clone(),
          content,
          tags,
          pinned,
          source_label,
          created_at_ms: now,
          updated_at_ms: now,
        });
      }
      locked.store.notes.sort_by(|a, b| {
        b.pinned
          .cmp(&a.pinned)
          .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
      });
      if locked.store.notes.len() > 500 {
        locked.store.notes.truncate(500);
      }
      self.mark_store_dirty();
      let saved_note = locked
        .store
        .notes
        .iter()
        .find(|n| n.title == title && n.updated_at_ms == now)
        .cloned();
      if let Some(note) = saved_note {
        let note_id = note.id.clone();
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "note_upsert",
          note_id,
          crate::self_hosted_sync::SyncEventPayload::NoteUpsert { note },
        );
      }
      let save_rev = self.bump_store_disk_revision();
      (save_rev, Self::snapshot_from_locked(&locked))
    };
    let (save_rev, snap) = snap;
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_note(
    &self,
    app: &AppHandle,
    note_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let clean_id = note_id.trim();
    let snap = {
      let mut locked = self.inner.lock().await;
      let before = locked.store.notes.len();
      locked.store.notes.retain(|n| n.id != clean_id);
      let save_rev = if locked.store.notes.len() != before {
        self.mark_store_dirty();
        Self::spawn_self_hosted_event_push(
          app,
          &locked.store.settings.webdav,
          &self.self_hosted_rt,
          "note_delete",
          clean_id.to_string(),
          crate::self_hosted_sync::SyncEventPayload::NoteDelete {
            note_id: clean_id.to_string(),
            deleted_at_ms: now_ms(),
          },
        );
        Some(self.bump_store_disk_revision())
      } else {
        None
      };
      (save_rev, Self::snapshot_from_locked(&locked))
    };
    let (save_rev, snap) = snap;
    if let Some(rev) = save_rev {
      self.persist_store_serialized(rev).await?;
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn export_note_markdown(
    &self,
    app: &AppHandle,
    note_id: &str,
  ) -> Result<ExportChatMarkdownResponse, String> {
    let note = {
      let locked = self.inner.lock().await;
      locked
        .store
        .notes
        .iter()
        .find(|n| n.id == note_id.trim())
        .cloned()
        .ok_or_else(|| "未找到对应的笔记".to_string())?
    };
    let mut md = format!("# {}\n\n", note.title);
    if !note.tags.is_empty() {
      md.push_str(&format!("Tags: {}\n\n", note.tags.join(", ")));
    }
    if let Some(ref src) = note.source_label {
      md.push_str(&format!("Source: {src}\n\n"));
    }
    md.push_str(&note.content);
    let raw_name = if note.title.trim().is_empty() {
      "note.md".to_string()
    } else {
      format!("{}.md", note.title.trim())
    };
    self.export_chat_markdown(app, &raw_name, &md).await
  }

  pub(super) fn sort_notes_vec(notes: &mut Vec<NoteRecord>) {
    notes.sort_by(|a, b| {
      b.pinned
        .cmp(&a.pinned)
        .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
    });
    if notes.len() > 500 {
      notes.truncate(500);
    }
  }

  pub async fn set_ai_note_access(
    &self,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      let save_rev = if locked.store.settings.ai_note_access_enabled != enabled {
        locked.store.settings.ai_note_access_enabled = enabled;
        self.mark_store_dirty();
        Some(self.bump_store_disk_revision())
      } else {
        None
      };
      (save_rev, Self::snapshot_from_locked(&locked))
    };
    let (save_rev, snap) = snap;
    if let Some(rev) = save_rev {
      self.persist_store_serialized(rev).await?;
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub(super) fn find_message_mut_locked<'a>(
    store: &'a mut AccountsStoreFile,
    scope: &str,
    target_id: &str,
    msg_id: &str,
  ) -> Option<&'a mut GroupChatMessage> {
    match scope.trim() {
      "group" => store
        .group_chats
        .iter_mut()
        .find(|g| g.id == target_id.trim())
        .and_then(|g| g.messages.iter_mut().find(|m| m.id == msg_id)),
      "direct" => {
        let (raw_pid, raw_uuid) = target_id.trim().split_once(':')?;
        let pid = ProviderId::parse(raw_pid)?;
        let uuid = normalize_uuid(raw_uuid)?;
        let chat = store.cue_direct_chats.iter_mut().find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &pid && c.account_uuid == uuid
        })?;
        if let Some(pos) = chat.messages.iter().position(|m| m.id == msg_id) {
          return Some(&mut chat.messages[pos]);
        }
        for topic in &mut chat.archived_topics {
          if let Some(pos) = topic.messages.iter().position(|m| m.id == msg_id) {
            return Some(&mut topic.messages[pos]);
          }
        }
        None
      }
      _ => None,
    }
  }

  pub(crate) fn apply_parsed_note_actions_locked(
    store: &mut AccountsStoreFile,
    parsed: Vec<note_agent::ParsedNoteAction>,
    source_label: &str,
    allow_read_followup: bool,
  ) -> (Vec<AiNoteActionRecord>, Vec<(String, String, String)>, bool) {
    let now = now_ms();
    let clean_source = source_label
      .trim()
      .chars()
      .take(80)
      .collect::<String>();
    let source_opt = if clean_source.is_empty() {
      None
    } else {
      Some(clean_source)
    };

    let mut records = Vec::new();
    let mut read_payloads = Vec::new();
    let mut store_mutated = false;

    for act in parsed {
      let action_id = Uuid::new_v4().hyphenated().to_string();
      match act.kind {
        AiNoteActionKind::Create => {
          let raw_content = act
            .content
            .unwrap_or_default()
            .trim_end()
            .chars()
            .take(50_000)
            .collect::<String>();
          let raw_title = act
            .title
            .unwrap_or_default()
            .trim()
            .chars()
            .take(120)
            .collect::<String>();
          if raw_title.is_empty() && raw_content.trim().is_empty() {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Create,
              status: AiNoteActionStatus::Error,
              note_id: None,
              title: "新建笔记".to_string(),
              content: String::new(),
              tags: Vec::new(),
              pinned: act.pinned,
              previous_note: None,
              summary: None,
              error: Some("笔记标题与正文同时为空".to_string()),
            });
            continue;
          }
          let title = if raw_title.is_empty() {
            raw_content
              .lines()
              .map(str::trim)
              .find(|l| !l.is_empty())
              .map(|l| l.trim_start_matches(['#', '-', '*', ' ']).chars().take(36).collect::<String>())
              .filter(|s| !s.is_empty())
              .unwrap_or_else(|| "AI 新建笔记".to_string())
          } else {
            raw_title
          };
          let tags = act.tags.unwrap_or_default();
          let pinned = act.pinned.unwrap_or(false);
          let new_id = Uuid::new_v4().hyphenated().to_string();
          store.notes.push(NoteRecord {
            id: new_id.clone(),
            title: title.clone(),
            content: raw_content.clone(),
            tags: tags.clone(),
            pinned,
            source_label: source_opt.clone(),
            created_at_ms: now,
            updated_at_ms: now,
          });
          Self::sort_notes_vec(&mut store.notes);
          store_mutated = true;
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Create,
            status: AiNoteActionStatus::Executed,
            note_id: Some(new_id),
            title,
            content: raw_content,
            tags,
            pinned: Some(pinned),
            previous_note: None,
            summary: Some("已自动新建笔记".to_string()),
            error: None,
          });
        }
        AiNoteActionKind::Append => {
          let append_body = act
            .content
            .unwrap_or_default()
            .trim()
            .chars()
            .take(50_000)
            .collect::<String>();
          let target_id = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .map(|n| n.id.clone());
          let Some(tid) = target_id else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Append,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: append_body,
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("未找到可追加的目标笔记".to_string()),
            });
            continue;
          };
          if append_body.is_empty() {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Append,
              status: AiNoteActionStatus::Error,
              note_id: Some(tid),
              title: act.title.unwrap_or_default(),
              content: String::new(),
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("追加内容不能为空".to_string()),
            });
            continue;
          }
          if let Some(existing) = store.notes.iter_mut().find(|n| n.id == tid) {
            let prev = existing.clone();
            if existing.content.trim().is_empty() {
              existing.content = append_body.clone();
            } else {
              let merged = format!("{}\n\n{}", existing.content.trim_end(), append_body);
              existing.content = merged.chars().take(50_000).collect();
            }
            existing.updated_at_ms = now;
            let note_title = existing.title.clone();
            Self::sort_notes_vec(&mut store.notes);
            store_mutated = true;
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Append,
              status: AiNoteActionStatus::Executed,
              note_id: Some(tid),
              title: note_title,
              content: append_body,
              tags: Vec::new(),
              pinned: None,
              previous_note: Some(prev),
              summary: Some("已自动追加内容".to_string()),
              error: None,
            });
          }
        }
        AiNoteActionKind::Replace => {
          let new_content = act
            .content
            .unwrap_or_default()
            .trim_end()
            .chars()
            .take(50_000)
            .collect::<String>();
          let target = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .cloned();
          let Some(existing) = target else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Replace,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: new_content,
              tags: act.tags.unwrap_or_default(),
              pinned: act.pinned,
              previous_note: None,
              summary: None,
              error: Some("未找到可改写的目标笔记".to_string()),
            });
            continue;
          };
          let new_title = act
            .title
            .map(|s| s.trim().chars().take(120).collect::<String>())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| existing.title.clone());
          let preview: String = new_content
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(70)
            .collect();
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Replace,
            status: AiNoteActionStatus::PendingApproval,
            note_id: Some(existing.id),
            title: new_title,
            content: new_content,
            tags: act.tags.unwrap_or_default(),
            pinned: act.pinned,
            previous_note: None,
            summary: Some(if preview.is_empty() {
              "请求改写整篇笔记内容（需确认）".to_string()
            } else {
              format!("请求改写：{preview}")
            }),
            error: None,
          });
        }
        AiNoteActionKind::Delete => {
          let target = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .cloned();
          let Some(existing) = target else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Delete,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: String::new(),
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("未找到待删除的目标笔记".to_string()),
            });
            continue;
          };
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Delete,
            status: AiNoteActionStatus::PendingApproval,
            note_id: Some(existing.id),
            title: existing.title,
            content: String::new(),
            tags: Vec::new(),
            pinned: None,
            previous_note: None,
            summary: Some("请求删除整篇笔记（需确认）".to_string()),
            error: None,
          });
        }
        AiNoteActionKind::Read => {
          let target = note_agent::resolve_target_note(
            &store.notes,
            act.note_id.as_deref(),
            act.title.as_deref(),
          )
          .cloned();
          let Some(existing) = target else {
            records.push(AiNoteActionRecord {
              id: action_id,
              kind: AiNoteActionKind::Read,
              status: AiNoteActionStatus::Error,
              note_id: act.note_id,
              title: act.title.unwrap_or_else(|| "未知笔记".to_string()),
              content: String::new(),
              tags: Vec::new(),
              pinned: None,
              previous_note: None,
              summary: None,
              error: Some("未找到可读取的目标笔记".to_string()),
            });
            continue;
          };
          if allow_read_followup
            && read_payloads.len() < 2
            && !read_payloads.iter().any(|(id, _, _)| id == &existing.id)
          {
            read_payloads.push((
              existing.id.clone(),
              existing.title.clone(),
              existing.content.chars().take(8000).collect(),
            ));
          }
          records.push(AiNoteActionRecord {
            id: action_id,
            kind: AiNoteActionKind::Read,
            status: AiNoteActionStatus::Executed,
            note_id: Some(existing.id),
            title: existing.title,
            content: String::new(),
            tags: Vec::new(),
            pinned: None,
            previous_note: None,
            summary: Some(if allow_read_followup {
              "已读取全文并自动回传给 AI 继续作答".to_string()
            } else {
              "已读取全文".to_string()
            }),
            error: None,
          });
        }
      }
    }

    (records, read_payloads, store_mutated)
  }

  fn push_note_sync_events_for_actions_locked(
    &self,
    app: &AppHandle,
    locked: &InnerState,
    actions: &[AiNoteActionRecord],
  ) {
    let mut pushed_upserts = HashSet::<String>::new();
    let mut pushed_deletes = HashSet::<String>::new();
    for action in actions {
      match (action.status, action.kind) {
        (
          AiNoteActionStatus::Executed,
          AiNoteActionKind::Create | AiNoteActionKind::Append | AiNoteActionKind::Replace,
        ) => {
          if let Some(nid) = action.note_id.as_deref() {
            if pushed_upserts.insert(nid.to_string()) {
              if let Some(note) = locked.store.notes.iter().find(|n| n.id == nid).cloned() {
                Self::spawn_self_hosted_event_push(
                  app,
                  &locked.store.settings.webdav,
                  &self.self_hosted_rt,
                  "note_upsert",
                  note.id.clone(),
                  crate::self_hosted_sync::SyncEventPayload::NoteUpsert { note },
                );
              }
            }
          }
        }
        (AiNoteActionStatus::Executed, AiNoteActionKind::Delete)
        | (AiNoteActionStatus::Undone, AiNoteActionKind::Create) => {
          if let Some(nid) = action.note_id.as_deref() {
            if pushed_deletes.insert(nid.to_string()) {
              Self::spawn_self_hosted_event_push(
                app,
                &locked.store.settings.webdav,
                &self.self_hosted_rt,
                "note_delete",
                nid.to_string(),
                crate::self_hosted_sync::SyncEventPayload::NoteDelete {
                  note_id: nid.to_string(),
                  deleted_at_ms: now_ms(),
                },
              );
            }
          }
        }
        (
          AiNoteActionStatus::Undone,
          AiNoteActionKind::Append | AiNoteActionKind::Replace | AiNoteActionKind::Delete,
        ) => {
          let nid_opt = action
            .previous_note
            .as_ref()
            .map(|n| n.id.as_str())
            .or(action.note_id.as_deref());
          if let Some(nid) = nid_opt {
            if pushed_upserts.insert(nid.to_string()) {
              if let Some(note) = locked.store.notes.iter().find(|n| n.id == nid).cloned() {
                Self::spawn_self_hosted_event_push(
                  app,
                  &locked.store.settings.webdav,
                  &self.self_hosted_rt,
                  "note_upsert",
                  note.id.clone(),
                  crate::self_hosted_sync::SyncEventPayload::NoteUpsert { note },
                );
              }
            }
          }
        }
        _ => {}
      }
    }
  }

  pub(super) async fn process_ai_note_actions_for_direct(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    msg_id: &str,
    raw_reply: &str,
    orig_user_msg: &str,
    allow_read_followup: bool,
  ) -> Option<String> {
    let parsed = note_agent::parse_note_actions(raw_reply);
    if parsed.is_empty() {
      return None;
    }

    let target_id = format!("{}:{}", key.provider_id.as_str(), key.uuid);
    let (snap_opt, followup_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.store.settings.ai_note_access_enabled {
        return None;
      }
      let source_label = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .map(|a| format!("AI 单聊 · {}", a.alias))
        .unwrap_or_else(|| "AI 单聊".to_string());
      let (records, read_payloads, store_mutated) =
        Self::apply_parsed_note_actions_locked(&mut locked.store, parsed, &source_label, allow_read_followup);
      if records.is_empty() {
        return None;
      }
      let synced_records = if store_mutated {
        Some(records.clone())
      } else {
        None
      };
      if let Some(msg) = Self::find_message_mut_locked(&mut locked.store, "direct", &target_id, msg_id) {
        msg.note_actions = records;
      }
      self.schedule_debounced_store_save();
      if store_mutated {
        self.mark_store_dirty();
        if let Some(ref synced) = synced_records {
          self.push_note_sync_events_for_actions_locked(app, &locked, synced);
        }
      }
      let followup = if read_payloads.is_empty() {
        None
      } else {
        Some(note_agent::build_read_followup_prompt(orig_user_msg, &read_payloads))
      };
      (Some(Self::snapshot_from_locked(&locked)), followup)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    followup_opt
  }

  pub(super) async fn process_ai_note_actions_for_group(
    &self,
    app: &AppHandle,
    group_id: &str,
    msg_id: &str,
    raw_reply: &str,
    orig_user_msg: &str,
    allow_read_followup: bool,
  ) -> Option<String> {
    let parsed = note_agent::parse_note_actions(raw_reply);
    if parsed.is_empty() {
      return None;
    }

    let (snap_opt, followup_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.store.settings.ai_note_access_enabled {
        return None;
      }
      let source_label = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .map(|g| format!("群聊 · {}", g.name))
        .unwrap_or_else(|| "AI 群聊".to_string());
      let (records, read_payloads, store_mutated) =
        Self::apply_parsed_note_actions_locked(&mut locked.store, parsed, &source_label, allow_read_followup);
      if records.is_empty() {
        return None;
      }
      let synced_records = if store_mutated {
        Some(records.clone())
      } else {
        None
      };
      if let Some(msg) = Self::find_message_mut_locked(&mut locked.store, "group", group_id, msg_id) {
        msg.note_actions = records;
      }
      self.schedule_debounced_store_save();
      if store_mutated {
        self.mark_store_dirty();
        if let Some(ref synced) = synced_records {
          self.push_note_sync_events_for_actions_locked(app, &locked, synced);
        }
      }
      let followup = if read_payloads.is_empty() {
        None
      } else {
        Some(note_agent::build_read_followup_prompt(orig_user_msg, &read_payloads))
      };
      (Some(Self::snapshot_from_locked(&locked)), followup)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    followup_opt
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn handle_direct_reply_note_actions(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    proxy_url: &Option<Url>,
    timezone: &Option<String>,
    external_agent: &Option<ExternalAgentRecord>,
    orig_content: &str,
    assistant_msg_id: &str,
    raw_reply: &str,
    allow_read_followup: bool,
  ) {
    let Some(followup_prompt) = self
      .process_ai_note_actions_for_direct(
        app,
        key,
        assistant_msg_id,
        raw_reply,
        orig_content,
        allow_read_followup,
      )
      .await
    else {
      return;
    };

    let prep = {
      let mut locked = self.inner.lock().await;
      let alias = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .map(|a| a.alias.clone())
        .or_else(|| external_agent.as_ref().map(|e| e.name.clone()))
        .unwrap_or_else(|| "助手".to_string());
      let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
        c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
          && c.account_uuid == key.uuid
      }) else {
        return;
      };
      let followup_id = Uuid::new_v4().hyphenated().to_string();
      let new_msg = GroupChatMessage {
        id: followup_id.clone(),
        role: "assistant".to_string(),
        sender: Some(key.clone()),
        sender_name: alias,
        content: String::new(),
        created_at_ms: now_ms(),
        status: GroupReplyStatus::Sending,
        targets: Vec::new(),
        error: None,
        stage_label: Some("已读取笔记，继续回复…".to_string()),
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
      };
      let (bound_thread_url, last_remote_event_id) = if chat.messages.iter().any(|m| m.id == assistant_msg_id) {
        chat.messages.push(new_msg);
        (chat.thread_url.clone(), chat.last_remote_event_id.clone())
      } else if let Some(topic) = chat
        .archived_topics
        .iter_mut()
        .find(|t| t.messages.iter().any(|m| m.id == assistant_msg_id))
      {
        topic.messages.push(new_msg);
        (topic.thread_url.clone(), topic.last_remote_event_id.clone())
      } else {
        chat.messages.push(new_msg);
        (chat.thread_url.clone(), chat.last_remote_event_id.clone())
      };
      let save_rev = self.bump_store_disk_revision();
      (followup_id, bound_thread_url, last_remote_event_id, Self::snapshot_from_locked(&locked), save_rev)
    };

    if self.persist_store_serialized(prep.4).await.is_err() {
      return;
    }
    self.emit_snapshot(app, &prep.3);
    self.dispatch_direct_turn(
      app,
      key.clone(),
      proxy_url.clone(),
      timezone.clone(),
      external_agent.clone(),
      orig_content.to_string(),
      Vec::new(),
      prep.1,
      prep.2,
      Some(followup_prompt),
      None,
      prep.0,
      false,
    );
  }

  pub(super) async fn append_group_note_followup_message(
    &self,
    app: &AppHandle,
    group_id: &str,
    member_key: &AccountKey,
    hop_depth: u8,
  ) -> Option<String> {
    let (fid, snap, save_rev) = {
      let mut locked = self.inner.lock().await;
      let g_idx = locked.store.group_chats.iter().position(|g| g.id == group_id)?;
      let alias = Self::resolve_member_alias_locked(&locked, member_key)
        .unwrap_or_else(|| member_key.uuid.chars().take(6).collect());
      let fid = Uuid::new_v4().hyphenated().to_string();
      locked.store.group_chats[g_idx].messages.push(GroupChatMessage {
        id: fid.clone(),
        role: "assistant".to_string(),
        sender: Some(member_key.clone()),
        sender_name: alias,
        content: String::new(),
        created_at_ms: now_ms(),
        status: GroupReplyStatus::Queued,
        targets: Vec::new(),
        error: None,
        stage_label: Some("已读取笔记，继续回复…".to_string()),
        hop_depth,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
      });
      let save_rev = self.bump_store_disk_revision();
      (fid, Self::snapshot_from_locked(&locked), save_rev)
    };
    self.persist_store_serialized(save_rev).await.ok()?;
    self.emit_snapshot(app, &snap);
    Some(fid)
  }

  pub(crate) fn resolve_single_note_action_locked(
    store: &mut AccountsStoreFile,
    action: &mut AiNoteActionRecord,
    approve: bool,
  ) -> Result<bool, String> {
    if action.status != AiNoteActionStatus::PendingApproval {
      return Err("该笔记操作已处理，无需重复确认".to_string());
    }
    let mut store_mutated = false;
    if !approve {
      action.status = AiNoteActionStatus::Rejected;
      action.summary = Some("已忽略此操作".to_string());
      return Ok(false);
    }

    match action.kind {
      AiNoteActionKind::Replace => {
        let found_idx = action
          .note_id
          .as_deref()
          .and_then(|id| store.notes.iter().position(|n| n.id == id));
        if let Some(idx) = found_idx {
          let existing = store.notes[idx].clone();
          action.previous_note = Some(existing);
          let target_mut = &mut store.notes[idx];
          if !action.title.trim().is_empty() {
            target_mut.title = action.title.trim().chars().take(120).collect();
          }
          target_mut.content = action.content.chars().take(50_000).collect();
          if !action.tags.is_empty() {
            target_mut.tags = action.tags.clone();
          }
          if let Some(p) = action.pinned {
            target_mut.pinned = p;
          }
          target_mut.updated_at_ms = now_ms();
          Self::sort_notes_vec(&mut store.notes);
          action.status = AiNoteActionStatus::Executed;
          action.summary = Some("已确认改写笔记".to_string());
          store_mutated = true;
        } else {
          action.status = AiNoteActionStatus::Error;
          action.error = Some("原笔记已不存在，无法改写".to_string());
        }
      }
      AiNoteActionKind::Delete => {
        let found_idx = action
          .note_id
          .as_deref()
          .and_then(|id| store.notes.iter().position(|n| n.id == id));
        if let Some(idx) = found_idx {
          let removed = store.notes.remove(idx);
          action.previous_note = Some(removed);
          action.status = AiNoteActionStatus::Executed;
          action.summary = Some("已确认删除笔记".to_string());
          store_mutated = true;
        } else {
          action.status = AiNoteActionStatus::Error;
          action.error = Some("目标笔记已不存在".to_string());
        }
      }
      _ => {
        return Err("仅改写或删除操作需要确认".to_string());
      }
    }
    Ok(store_mutated)
  }

  pub(crate) fn undo_single_note_action_locked(
    store: &mut AccountsStoreFile,
    action: &mut AiNoteActionRecord,
  ) -> Result<(), String> {
    if action.status != AiNoteActionStatus::Executed {
      return Err("当前状态不可撤销".to_string());
    }
    if action.kind == AiNoteActionKind::Read {
      return Err("读取操作不支持撤销".to_string());
    }
    match action.kind {
      AiNoteActionKind::Create => {
        if let Some(ref nid) = action.note_id {
          store.notes.retain(|n| &n.id != nid);
        }
        action.summary = Some("已撤销新建（笔记已移除）".to_string());
      }
      AiNoteActionKind::Append | AiNoteActionKind::Replace => {
        let prev = action
          .previous_note
          .clone()
          .ok_or_else(|| "缺少修改前快照，无法撤销".to_string())?;
        if let Some(slot) = store.notes.iter_mut().find(|n| n.id == prev.id) {
          *slot = prev;
        } else {
          store.notes.push(prev);
        }
        Self::sort_notes_vec(&mut store.notes);
        action.summary = Some("已恢复修改前内容".to_string());
      }
      AiNoteActionKind::Delete => {
        let prev = action
          .previous_note
          .clone()
          .ok_or_else(|| "缺少删除前快照，无法恢复".to_string())?;
        if !store.notes.iter().any(|n| n.id == prev.id) {
          store.notes.push(prev);
          Self::sort_notes_vec(&mut store.notes);
        }
        action.summary = Some("已恢复被删除笔记".to_string());
      }
      AiNoteActionKind::Read => unreachable!(),
    }
    action.status = AiNoteActionStatus::Undone;
    Ok(())
  }

  pub(crate) fn resolve_ai_note_action_locked(
    store: &mut AccountsStoreFile,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
    approve: bool,
  ) -> Result<bool, String> {
    let mut next_action = {
      let msg = Self::find_message_mut_locked(store, scope, target_id, msg_id)
        .ok_or_else(|| "未找到对应的消息记录".to_string())?;
      msg
        .note_actions
        .iter()
        .find(|a| a.id == action_id)
        .cloned()
        .ok_or_else(|| "未找到对应的笔记操作记录".to_string())?
    };
    let store_mutated = Self::resolve_single_note_action_locked(store, &mut next_action, approve)?;
    if let Some(msg) = Self::find_message_mut_locked(store, scope, target_id, msg_id) {
      if let Some(slot) = msg.note_actions.iter_mut().find(|a| a.id == action_id) {
        *slot = next_action;
      }
    }
    Ok(store_mutated)
  }

  pub(crate) fn undo_ai_note_action_locked(
    store: &mut AccountsStoreFile,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
  ) -> Result<(), String> {
    let mut next_action = {
      let msg = Self::find_message_mut_locked(store, scope, target_id, msg_id)
        .ok_or_else(|| "未找到对应的消息记录".to_string())?;
      msg
        .note_actions
        .iter()
        .find(|a| a.id == action_id)
        .cloned()
        .ok_or_else(|| "未找到对应的笔记操作记录".to_string())?
    };
    Self::undo_single_note_action_locked(store, &mut next_action)?;
    if let Some(msg) = Self::find_message_mut_locked(store, scope, target_id, msg_id) {
      if let Some(slot) = msg.note_actions.iter_mut().find(|a| a.id == action_id) {
        *slot = next_action;
      }
    }
    Ok(())
  }

  pub async fn resolve_ai_note_action(
    &self,
    app: &AppHandle,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
    approve: bool,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      let store_mutated = Self::resolve_ai_note_action_locked(
        &mut locked.store,
        scope,
        target_id,
        msg_id,
        action_id,
        approve,
      )?;
      if store_mutated {
        self.mark_store_dirty();
        let resolved_action = Self::find_message_mut_locked(&mut locked.store, scope, target_id, msg_id)
          .and_then(|msg| msg.note_actions.iter().find(|a| a.id == action_id).cloned());
        if let Some(act) = resolved_action {
          self.push_note_sync_events_for_actions_locked(app, &locked, &[act]);
        }
      }
      let save_rev = self.bump_store_disk_revision();
      (save_rev, Self::snapshot_from_locked(&locked))
    };
    let (save_rev, snap) = snap;
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn undo_ai_note_action(
    &self,
    app: &AppHandle,
    scope: &str,
    target_id: &str,
    msg_id: &str,
    action_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let snap = {
      let mut locked = self.inner.lock().await;
      Self::undo_ai_note_action_locked(&mut locked.store, scope, target_id, msg_id, action_id)?;
      self.mark_store_dirty();
      let undone_action = Self::find_message_mut_locked(&mut locked.store, scope, target_id, msg_id)
        .and_then(|msg| msg.note_actions.iter().find(|a| a.id == action_id).cloned());
      if let Some(act) = undone_action {
        self.push_note_sync_events_for_actions_locked(app, &locked, &[act]);
      }
      let save_rev = self.bump_store_disk_revision();
      (save_rev, Self::snapshot_from_locked(&locked))
    };
    let (save_rev, snap) = snap;
    let _ = self.persist_store_serialized(save_rev).await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  #[allow(dead_code)]
  pub async fn save_clipped_webview_note(
    &self,
    app: &AppHandle,
    raw_title: &str,
    raw_content: &str,
    raw_source_url: Option<&str>,
    raw_tags: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_url = raw_source_url
      .map(str::trim)
      .filter(|u| !u.is_empty())
      .and_then(|u| Url::parse(u).ok())
      .filter(|u| matches!(u.scheme(), "http" | "https"));
    let source_label = clean_url
      .as_ref()
      .and_then(|u| u.host_str())
      .map(|h| format!("网页剪藏 · {h}"))
      .unwrap_or_else(|| "网页剪藏".to_string());
    let body = raw_content.trim();
    let combined_content = match clean_url {
      Some(ref u) if !body.contains(u.as_str()) => {
        if body.is_empty() {
          format!("> 来源：{u}")
        } else {
          format!("> 来源：{u}\n\n{body}")
        }
      }
      _ => body.to_string(),
    };
    let mut tags = raw_tags;
    if !tags.iter().any(|t| t.trim() == "剪藏") {
      tags.insert(0, "剪藏".to_string());
    }
    self
      .upsert_note(
        app,
        None,
        raw_title,
        &combined_content,
        tags,
        false,
        Some(&source_label),
      )
      .await
  }

  #[allow(dead_code)]
  pub async fn build_note_export_bundle(
    &self,
    note_id: &str,
    format: &str,
  ) -> Result<NoteExportBundle, String> {
    let note = {
      let locked = self.inner.lock().await;
      locked
        .store
        .notes
        .iter()
        .find(|n| n.id == note_id.trim())
        .cloned()
        .ok_or_else(|| "未找到对应的笔记".to_string())?
    };
    format_note_export_bundle(&note, format)
  }

}

#[cfg(test)]
mod notes_export_tests {
  use super::*;

  #[test]
  fn format_note_export_bundle_escapes_html_and_builds_markdown() {
    let note = NoteRecord {
      id: "n-1".to_string(),
      title: "Clip <script>alert(1)</script>".to_string(),
      content: "Hello <b>world</b> & \"quotes\"".to_string(),
      tags: vec!["剪藏".to_string(), "a<b".to_string()],
      pinned: false,
      source_label: Some("网页剪藏 · example.com".to_string()),
      created_at_ms: 100,
      updated_at_ms: 200,
    };

    let md = format_note_export_bundle(&note, "md").expect("md export");
    assert!(md.filename.ends_with(".md"));
    assert!(md.content.contains("# Clip <script>alert(1)</script>"));
    assert!(md.content.contains("Source: 网页剪藏 · example.com"));

    let html = format_note_export_bundle(&note, "html").expect("html export");
    assert!(html.filename.ends_with(".html"));
    assert!(!html.content.contains("<script>"));
    assert!(html.content.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.content.contains("&amp; &quot;quotes&quot;"));
    assert!(format_note_export_bundle(&note, "exe").is_err());
  }
}
