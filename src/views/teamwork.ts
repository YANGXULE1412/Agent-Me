import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import { sameAccountKey, formatShortTime } from "../utils/accountHelpers";
import { draftCommander, draftIssue, materialDelivery, type TeamDraft, type TeamTask } from "../utils/teamwork";

const expanded = new Map<string, boolean>();

export function renderTeamTasks(tasks: TeamTask[], query = ""): string {
  return tasks.filter(task => !query || [task.goal, ...task.members.map(m => m.reply)].join("\n").toLowerCase().includes(query))
    .map(task => {
      const final = task.commander && task.members.find(m => sameAccountKey(m.key, task.commander!));
      const complete = task.members.every(m => m.status === "done" || m.status === "error");
      const failed = task.members.filter(m => m.status === "error");
      const disposition = !complete ? t("进行中")
        : failed.length === task.members.length ? t("未取得回复")
        : failed.length ? t("部分失败") : t("已完成");
      const showDetails = expanded.get(task.id) ?? !complete;
      const conclusion = final ? final.reply : task.members.length === 1 ? task.members[0].reply : "";
      const title = final ? t("指挥") : t("文档分析");
      const steps = task.members.map(member => {
        const status = member.status === "done" ? t("完成") : member.status === "error" ? t("失败")
          : member.status === "queued" ? t("等待中") : t("处理中…");
        return `<div class="team-step">
          <div class="team-between"><strong>${escapeHtml(member.label)}</strong><span>${escapeHtml(status)}</span></div>
          ${member.instruction ? `<p>${escapeHtml(member.instruction)}</p>` : ""}
          ${member.reply && member.reply !== conclusion ? `<div class="team-text">${escapeHtml(member.reply)}</div>` : ""}
          ${member.error ? `<p class="team-warning">${escapeHtml(tBackend(member.error))}</p>` : ""}
        </div>`;
      }).join("");
      return `<article class="team-task" data-team-task="${escapeHtml(task.id)}">
        <div class="team-between"><b>${escapeHtml(title)} · ${escapeHtml(disposition)}</b><span>${escapeHtml(formatShortTime(task.createdAtMs))}</span></div>
        <div class="team-text team-goal">${escapeHtml(task.goal)}</div>
        ${task.fileNames.length ? `<p>${escapeHtml(task.fileNames.join(" · "))}</p>` : ""}
        ${failed.length ? `<p class="team-warning">${escapeHtml(t("请核对以下账号，未自动重发"))} · ${escapeHtml(failed.map(m => m.label).join("、"))}</p>` : ""}
        ${conclusion ? `<div class="team-text">${escapeHtml(conclusion)}</div>` : ""}
        ${!final && task.members.length > 1 || showDetails ? steps : ""}
        <div class="team-actions">
          ${final || task.members.length === 1 ? `<button type="button" class="mini-link-btn" data-team-details="${escapeHtml(task.id)}" aria-expanded="${showDetails}">${showDetails ? tHtml("收起") : final ? tHtml("查看分工") : tHtml("查看详情")}</button>` : ""}
          ${final && complete && task.origin.kind !== "group" ? task.savedGroupId
            ? `<span>${tHtml("已保留为群聊")}</span>`
            : `<button type="button" class="mini-link-btn" data-team-retain="${escapeHtml(task.id)}" title="${tHtml("保留任务、成员与结论，不复制原件")}">${tHtml("保留为群聊")}</button>` : ""}
          ${!complete ? `<button type="button" class="mini-link-btn" data-team-cancel="${escapeHtml(task.id)}" title="${tHtml("未开始的成员不再发送，正在处理的会尽快停止")}">${tHtml("停止")}</button>` : ""}
        </div>
      </article>`;
    }).join("");
}

export function bindTeamTasks(
  render: () => void,
  retain: (id: string) => Promise<void>,
  cancel: (id: string) => Promise<void>,
): void {
  document.querySelectorAll<HTMLButtonElement>("[data-team-cancel]").forEach(button => {
    button.onclick = async () => {
      button.disabled = true;
      try {
        await cancel(button.dataset.teamCancel!);
      } finally {
        button.disabled = false;
      }
    };
  });
  document.querySelectorAll<HTMLButtonElement>("[data-team-details]").forEach(button => {
    button.onclick = () => {
      expanded.set(button.dataset.teamDetails!, button.getAttribute("aria-expanded") !== "true");
      render();
    };
  });
  document.querySelectorAll<HTMLButtonElement>("[data-team-retain]").forEach(button => {
    button.onclick = async () => {
      button.disabled = true;
      try {
        await retain(button.dataset.teamRetain!);
      } finally {
        button.disabled = false;
      }
    };
  });
}

export function renderTeamDialog(draft: TeamDraft, overlay: string, webTasks: string): string {
  const commander = draftCommander(draft);
  const busy = draft.planning || draft.loading || draft.sending;
  const disabled = busy ? "disabled" : "";
  const rows = draft.rows.map((row, index) => {
    const lead = commander && sameAccountKey(row.key, commander);
    const fixed = lead || (draft.origin.kind !== "group" && !draft.team);
    const delivery = materialDelivery(draft, row.key).map(({ file, mode }) =>
      `${escapeHtml(file.name)} · ${mode === "original" ? tHtml("原件") : mode === "text" ? tHtml("提取正文") : tHtml("无法接收")}`
    ).join("<br>");
    return `<div class="team-row ${row.selected ? "selected" : ""}">
      <label><input type="checkbox" data-team-member="${index}" ${row.selected ? "checked" : ""} ${fixed || row.blocked ? "disabled" : disabled} />
        <b>${escapeHtml(row.label)}</b>
        ${lead ? `<span class="team-role">${tHtml("指挥")}</span>` : ""}
      </label>
      ${row.blocked ? `<div class="team-warning">${escapeHtml(row.blocked)}</div>` : ""}
      ${row.selected && draft.team ? lead ? `<p>${escapeHtml(row.instruction)}</p>` :
        `<textarea id="team-role-${index}" data-team-role="${index}" class="modal-textarea" rows="2" maxlength="3000" placeholder="${tHtml("填写分工与预期产出")}" aria-label="${escapeHtml(row.label)}" ${disabled}>${escapeHtml(row.instruction)}</textarea>` : ""}
      ${row.selected ? `<p>${lead ? tHtml("任务与成员结果") : draft.team ? tHtml("任务与本人分工") : tHtml("本次任务")}${delivery ? `<br>${delivery}` : ""}</p>` : ""}
      ${row.selected ? `<details data-team-preview="${index}"><summary>${tHtml("预览发送内容")}</summary><div class="team-text"></div></details>` : ""}
    </div>`;
  }).join("");
  const materials = draft.materials.map(({ file, included, original }, index) =>
    `<div class="team-file">
      <label><input type="checkbox" data-team-material="${index}" ${included ? "checked" : ""} ${disabled} />
        <b>${escapeHtml(file.name)}</b></label>
      ${draft.origin.kind !== "group" ? `<button type="button" class="mini-link-btn" data-team-remove="${index}" ${disabled}>${tHtml("移除附件")}</button>` : ""}
      ${file.documentError ? `<p class="team-warning">${escapeHtml(file.documentError)}</p>` : ""}
      ${file.documentWarnings?.map(w => `<p class="team-warning">${escapeHtml(w)}</p>`).join("") ?? ""}
      ${included && original && file.document && draft.rows.some(r => r.selected && (r.key.providerId === "muse" || r.key.providerId === "hark"))
        ? `<p class="team-warning">${tHtml("原件可能包含批注、隐藏内容和作者信息。仅发送正文可避免上传原件。")}</p>` : ""}
      ${file.textContent && file.document && file.dataBase64 && included ?
        `<label><input type="checkbox" data-team-original="${index}" ${original ? "checked" : ""} ${disabled} />${tHtml("Muse、Hark 发送原件，取消勾选改发正文")}</label>` : ""}
      ${file.textContent ? `<details><summary>${tHtml("预览正文（{0} 字）", [...file.textContent].length)}</summary><div class="team-text">${escapeHtml(file.textContent)}</div></details>` : ""}
    </div>`).join("");
  const issue = draftIssue(draft);
  return `<div class="${overlay}" role="dialog" aria-modal="true" aria-labelledby="team-title">
    <div class="modal-card team-dialog">
      <div class="team-between"><h2 id="team-title">${draft.team ? tHtml("组队") : tHtml("确认文档发送")}</h2>
        <button type="button" class="ghost-icon-btn" id="modal-cancel-btn" aria-label="${tHtml("关闭")}" ${draft.sending ? "disabled" : ""}>×</button>
      </div>
      <div class="team-body">
        ${webTasks}
        ${draft.history ? "" : `
        <label for="team-goal"><b>${tHtml("本次任务")}</b></label>
        <textarea class="modal-textarea" id="team-goal" rows="3" maxlength="20000" placeholder="${tHtml("写下本次要解决的问题…")}" ${disabled}>${escapeHtml(draft.goal)}</textarea>
        ${draft.team ? `<div class="team-between"><p>${tHtml("推荐时只把任务和候选通道代号发给指挥，不发送文件或私聊记录。")}</p>
          <button type="button" class="btn" id="team-plan" ${disabled}>${draft.planning ? tHtml("推荐中…") : tHtml("推荐分工")}</button></div>` : ""}
        ${materials ? `<h3>${tHtml("本次材料")}</h3>${materials}` : ""}
        ${draft.origin.kind !== "group" ? `<button type="button" id="team-add-files" class="mini-link-btn" ${disabled}>${tHtml("+ 添加文档")}</button>
          <input type="file" id="team-files" accept=".docx,.xlsx,.pdf,.doc,.xls" multiple hidden />` : ""}
        <h3>${tHtml("接收账号")}</h3>
        ${draft.origin.kind === "web" ? `<button type="button" id="team-mode" class="mini-link-btn" ${disabled}>${draft.team ? tHtml("只发文档给当前账号") : tHtml("组队")}</button>` : ""}
        <p>${tHtml("仅发送给勾选的账号。@、自动选号和故障转移不会增加接收人。")}</p>
        ${rows}
        <p>${tHtml("只发送本次任务和勾选的材料，不复制私聊历史、笔记或其他附件。结果保存在本机。")}</p>
        ${draft.team ? `<p>${tHtml("指挥核对每位成员回复的前 2800 字，可在分工中查看完整回复。")}</p>` : ""}`}
      </div>
      ${draft.error ? `<div role="alert" class="team-warning">${escapeHtml(draft.error)}</div>` : ""}
      ${draft.history ? (draft.rows[0]?.blocked ? "" : `<button type="button" class="btn primary" id="team-again">${tHtml("新任务")}</button>`) : `
        <div class="team-between team-footer">
          <span id="team-issue" role="status">${draft.loading ? tHtml("正在本地提取文档…") : escapeHtml(issue)}</span>
          <button type="button" class="btn primary" id="team-confirm" ${issue || busy ? "disabled" : ""}>${draft.sending ? tHtml("发送中…") : draft.team ? tHtml("确认派发") : tHtml("确认发送")}</button>
        </div>`}
    </div>
  </div>`;
}
