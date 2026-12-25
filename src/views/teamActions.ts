import { invoke } from "@tauri-apps/api/core";
import { escapeHtml, t, tBackend } from "../i18n";
import type { ManagerSnapshot } from "../types";
import type { DirectDraftAttachment } from "../state/uiTypes";
import { applyRecommendation, confirmedPayload, draftIssue, memberPreview, recommendationInput, type Assignment, type TeamDraft, type TeamOrigin, type TeamTask } from "../utils/teamwork";
import { isPreviewDocument, previewDocument } from "../utils/documentPreview";
import { renderTeamTasks } from "./teamwork";

export function documentDraft(file: File): DirectDraftAttachment {
  return {
    name: file.name,
    mimeType: file.type || "application/octet-stream",
    size: file.size,
    isBinary: true,
    document: file,
  };
}

async function readOriginal(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const base64 = String(reader.result).split(",")[1];
      if (base64) resolve(base64);
      else reject(new Error(t("原件为空或读取失败")));
    };
    reader.onerror = reader.onabort = () => reject(new Error(t("读取原件失败")));
    reader.readAsDataURL(file);
  });
}

export async function prepareTeamDocuments(draft: TeamDraft, refresh: () => void): Promise<void> {
  const pending = draft.materials.filter(({ file }) => file.document && !file.dataBase64 && !file.documentError);
  if (!pending.length) return;
  draft.loading = true;
  refresh();
  try {
    for (const { file } of pending) {
      const source = file.document!;
      let original: string | undefined;
      try {
        if (!source.size || source.size > 20 * 1024 * 1024) throw new Error(t("原件为空或超过 20 MB"));
        original = await readOriginal(source);
        const preview = await previewDocument(source);
        if (!preview.text.trim()) throw new Error(t("文档没有可提取的正文"));
        file.textContent = preview.text;
        file.documentWarnings = preview.warnings;
      } catch (err) {
        file.documentError = t("未能提取正文，请更换文件或仅选择可接收原件的账号。{0}", err instanceof Error ? err.message : String(err));
      } finally {
        file.dataBase64 = original;
      }
    }
  } finally {
    draft.loading = false;
    refresh();
  }
}

const history = new Map<string, { version: string; tasks: TeamTask[]; error?: string }>();
const SUPPORTED_WEB_TEAM_PROVIDERS = new Set(["muse", "hark", "dot", "xiaodou", "cue", "api", "cli", "momo"]);
let localTaskPresenceVersion = "";
const localTaskPresence = new Map<string, boolean>();
const localTaskPresencePending = new Set<string>();

export function cancelTeamPlanning(draft: TeamDraft): void {
  if (!draft.planning) return;
  draft.planning = false;
  void invoke("cancel_team_task", { id: "__planning__" }).catch(() => {});
}

export function hasLocalTeamTasks(state: ManagerSnapshot, origin: TeamOrigin, refresh: () => void): boolean {
  const version = state.localTeamTasksVersion;
  if (!version) {
    if (localTaskPresenceVersion) {
      localTaskPresenceVersion = "";
      localTaskPresence.clear();
      localTaskPresencePending.clear();
    }
    return false;
  }
  if (origin.kind !== "group" && !SUPPORTED_WEB_TEAM_PROVIDERS.has(origin.owner.providerId)) {
    return false;
  }
  if (localTaskPresenceVersion !== version) {
    localTaskPresenceVersion = version;
    localTaskPresence.clear();
    localTaskPresencePending.clear();
  }
  const key = JSON.stringify(origin);
  if (localTaskPresence.has(key)) {
    return localTaskPresence.get(key) === true;
  }
  if (!localTaskPresencePending.has(key)) {
    localTaskPresencePending.add(key);
    void invoke<TeamTask[]>("list_local_team_tasks", { origin }).then(tasks => {
      if (localTaskPresenceVersion !== version) return;
      localTaskPresencePending.delete(key);
      const prev = localTaskPresence.get(key) === true;
      const hasTasks = tasks.length > 0;
      localTaskPresence.set(key, hasTasks);
      if (hasTasks !== prev) refresh();
    }, () => {
      if (localTaskPresenceVersion !== version) return;
      localTaskPresencePending.delete(key);
      localTaskPresence.set(key, false);
    });
  }
  return false;
}

export function localTaskHtml(state: ManagerSnapshot, origin: TeamOrigin, refresh: () => void, query = ""): string {
  const key = JSON.stringify(origin);
  const version = state.localTeamTasksVersion;
  if (!version) return "";
  let cached = history.get(key);
  if (cached?.version !== version) {
    const next = { version, tasks: cached?.tasks ?? [], error: "" };
    history.set(key, next);
    if (history.size > 30) history.delete(history.keys().next().value!);
    cached = next;
    void invoke<TeamTask[]>("list_local_team_tasks", { origin }).then(tasks => {
      if (history.get(key) !== next) return;
      next.tasks = tasks;
      refresh();
    }, () => {
      next.error = t("读取本机任务失败，请重新打开会话");
      refresh();
    });
  }
  if (cached.error) return `<div class="team-warning">${escapeHtml(cached.error)}</div>`;
  return renderTeamTasks(cached.tasks, query);
}

export function bindTeamDialog(
  draft: TeamDraft,
  refresh: () => void,
  onAccepted: () => Promise<void>,
  onNew: (changeMode: boolean) => void,
): void {
  const busy = () => draft.planning || draft.sending || draft.loading;
  const previews = document.querySelectorAll<HTMLDetailsElement>("[data-team-preview]");
  const refreshPreview = (details: HTMLDetailsElement) => {
    const content = details.querySelector<HTMLElement>(".team-text");
    if (content) content.textContent = details.open ? memberPreview(draft, draft.rows[Number(details.dataset.teamPreview)]) : "";
  };
  previews.forEach(details => details.ontoggle = () => refreshPreview(details));
  const refreshValidation = () => {
    previews.forEach(refreshPreview);
    const issue = draftIssue(draft);
    const status = document.querySelector<HTMLElement>("#team-issue");
    if (status) status.textContent = issue;
    const confirm = document.querySelector<HTMLButtonElement>("#team-confirm");
    if (confirm) confirm.disabled = Boolean(issue || busy());
  };
  document.querySelector<HTMLTextAreaElement>("#team-goal")?.addEventListener("input", ev => {
    draft.goal = (ev.currentTarget as HTMLTextAreaElement).value;
    refreshValidation();
  });
  document.querySelectorAll<HTMLInputElement>("[data-team-member]").forEach(input => {
    input.onchange = () => {
      draft.rows[Number(input.dataset.teamMember)].selected = input.checked;
      refresh();
    };
  });
  document.querySelectorAll<HTMLTextAreaElement>("[data-team-role]").forEach(input => {
    input.oninput = () => {
      draft.rows[Number(input.dataset.teamRole)].instruction = input.value;
      refreshValidation();
    };
  });
  document.querySelectorAll<HTMLInputElement>("[data-team-material]").forEach(input => {
    input.onchange = () => {
      draft.materials[Number(input.dataset.teamMaterial)].included = input.checked;
      refresh();
    };
  });
  document.querySelectorAll<HTMLInputElement>("[data-team-original]").forEach(input => {
    input.onchange = () => {
      draft.materials[Number(input.dataset.teamOriginal)].original = input.checked;
      refresh();
    };
  });
  document.querySelectorAll<HTMLButtonElement>("[data-team-remove]").forEach(button => {
    button.onclick = () => {
      if (busy()) return;
      draft.materials.splice(Number(button.dataset.teamRemove), 1);
      draft.error = "";
      refresh();
    };
  });
  document.querySelector("#team-again")?.addEventListener("click", () => onNew(false));
  document.querySelector("#team-mode")?.addEventListener("click", () => onNew(true));
  document.querySelector("#team-add-files")?.addEventListener("click", () => {
    document.querySelector<HTMLInputElement>("#team-files")?.click();
  });
  document.querySelector<HTMLInputElement>("#team-files")?.addEventListener("change", async event => {
    if (busy()) return;
    draft.error = "";
    for (const file of Array.from((event.currentTarget as HTMLInputElement).files ?? [])) {
      if (!isPreviewDocument(file.name) && !/\.(doc|xls)$/i.test(file.name)) {
        draft.error = t("请选择 Word、Excel 或 PDF 文档");
        continue;
      }
      if (draft.materials.length >= 3) {
        draft.error = t("单次最多附加 3 个文件");
        break;
      }
      draft.materials.push({ file: documentDraft(file), included: true, original: true });
    }
    await prepareTeamDocuments(draft, refresh);
    refresh();
  });
  document.querySelector("#team-plan")?.addEventListener("click", async () => {
    if (busy()) return;
    const input = recommendationInput(draft);
    if (!input.goal || [...input.goal].length > 1000 || !input.candidates.length) {
      draft.error = t("请填写 1 至 1000 字的任务，并确保至少有一个可用协作者");
      refresh();
      return;
    }
    draft.planning = true;
    draft.error = "";
    refresh();
    try {
      const assignments = await invoke<Assignment[]>("recommend_team", input);
      if (!draft.planning) return;
      applyRecommendation(draft, assignments);
    } catch (err) {
      if (!draft.planning) return;
      draft.error = tBackend(String(err));
    } finally {
      draft.planning = false;
      refresh();
    }
  });
  document.querySelector("#team-confirm")?.addEventListener("click", async () => {
    if (busy() || draftIssue(draft)) return;
    draft.sending = true;
    draft.error = "";
    refresh();
    try {
      await invoke<string>("dispatch_confirmed_work", { request: confirmedPayload(draft) });
    } catch (err) {
      draft.error = `${tBackend(String(err))} · ${t("未自动重发，请先核对原话题")}`;
      draft.sending = false;
      refresh();
      return;
    }
    draft.sending = false;
    await onAccepted();
  });
}
