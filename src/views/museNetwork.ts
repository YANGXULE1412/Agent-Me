import { escapeHtml, tBackend, tHtml } from "../i18n";
import type { ManagerSnapshot } from "../types";
import type { ModalMode } from "../state/uiTypes";
import { disambiguatedAccountName } from "../utils/accountHelpers";

export function networkAccounts(state: ManagerSnapshot) {
  const now = Date.now();
  return state.accounts.filter(a => {
    if (a.providerId !== "muse" || a.authState !== "authenticated") return false;
    const expires = a.cookieExpiresAtMs;
    if (expires != null && expires > 0 && expires <= now) return false;
    return !state.pendingCleanup?.some(k => k.providerId === a.providerId && k.uuid === a.uuid);
  });
}

export function renderMuseNetwork(
  state: ManagerSnapshot, dialog: Extract<ModalMode, { kind: "muse-network" }>, overlayClass: string,
) {
  const accounts = networkAccounts(state);
  const selected = accounts.some(a => a.uuid === dialog.uuid);
  const disabled = dialog.saving ? "disabled" : "";
  return `
    <div class="${overlayClass}" role="dialog" aria-modal="true" aria-labelledby="network-title">
      <div class="modal-card">
        <div class="modal-title" id="network-title">${tHtml("Muse 共享空间")}</div>
        ${accounts.length ? `
          <label for="network-account" class="modal-desc">${tHtml("选择 Muse 账号")}</label>
          <select class="modal-input" id="network-account" ${disabled}>
            ${selected ? "" : `<option disabled selected value="">${tHtml("请选择账号")}</option>`}
            ${accounts.map(a => {
              const label = disambiguatedAccountName(a, accounts);
              return `<option value="${escapeHtml(a.uuid)}" ${a.uuid === dialog.uuid ? "selected" : ""}>${escapeHtml(label)}</option>`;
            }).join("")}
          </select>
          <label for="network-link" class="modal-desc">${tHtml("邀请链接（选填）")}</label>
          <input class="modal-input" id="network-link" type="url" autocomplete="off" spellcheck="false" maxlength="4096"
            value="${escapeHtml(dialog.link)}" placeholder="https://muse.ai/…" ${disabled} />
          <div class="modal-desc">${tHtml("留空打开 Muse Network。加入邀请及权限设置在官网确认。")}</div>
        ` : `<div class="modal-desc">${tHtml("请先登录 Muse 账号")}</div>`}
        ${dialog.error ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(dialog.error))}</div>` : ""}
        <div class="modal-footer">
          <button id="modal-cancel-btn" type="button" class="btn" ${disabled}>${tHtml("取消")}</button>
          <button id="network-open" type="button" class="btn primary" ${!selected || dialog.saving ? "disabled" : ""}>
            ${dialog.saving ? tHtml("正在打开…") : tHtml("打开官网")}
          </button>
        </div>
      </div>
    </div>
  `;
}
