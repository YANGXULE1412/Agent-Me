import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import { ICON_QR_SCAN } from "../constants/ui";
import type { ModalMode } from "../state/uiTypes";
import type { ManagerSnapshot } from "../types";
import { disambiguatedAccountName, formatAccountEmail, isMobilePlatform } from "../utils/accountHelpers";
import { memberProviderTag } from "../utils/markdown";
import { formatLocalDateTime } from "../utils/quota";

export function renderSyncModalHtml(
  state: ManagerSnapshot,
  modal: Extract<ModalMode, { kind: "sync" }>,
  overlayClass: string
): string {
  const busyAny = Boolean(
    modal.lanShareBusy ||
      modal.lanPullBusy ||
      modal.lanScanBusy ||
      modal.webdavTestBusy ||
      modal.webdavPushBusy ||
      modal.webdavPullBusy ||
      modal.webdavAutoSaving ||
      modal.selfHostedAuthBusy ||
      modal.selfHostedPullEventsBusy ||
      modal.selfHostedDevicesBusy ||
      modal.selfHostedLogoutBusy ||
      Boolean(modal.selfHostedRevokingId) ||
      modal.cloudConfigQrBusy ||
      modal.cloudConfigImportBusy ||
      modal.fileExportBusy ||
      modal.fileImportBusy
  );
  const shareInfo = modal.lanShareInfo;
  const isRelayActive = shareInfo?.mode === "relay";
  const exportRes = modal.fileExportResult;
  const summary = modal.importSummary;
  const selectedKeySet = new Set(modal.selectedAccountKeys.map((k) => k.toLowerCase()));
  const totalSyncAccounts = state.accounts.length;
  const selectedSyncAccounts = state.accounts.filter((a) =>
    selectedKeySet.has(`${a.providerId}:${a.uuid}`.toLowerCase())
  ).length;
  const syncAccountPickerHtml =
    totalSyncAccounts > 0
      ? `
          <div class="sync-account-picker">
            <div class="sync-account-picker-head">
              <span id="sync-account-picker-count">${tHtml("同步 / 导出账号：{0}", selectedSyncAccounts === totalSyncAccounts ? t("全部 {0} 个", totalSyncAccounts) : t("已选 {0} / {1} 个", selectedSyncAccounts, totalSyncAccounts))}</span>
              <button id="sync-account-picker-toggle" class="mini-btn" type="button" ${busyAny ? "disabled" : ""}>${modal.accountPickerExpanded ? t("收起") : t("选择账号")}</button>
            </div>
            ${
              modal.accountPickerExpanded
                ? `
              <div class="sync-account-picker-actions">
                <button id="sync-account-select-all" class="mini-btn" type="button" ${busyAny ? "disabled" : ""}>${tHtml("全选")}</button>
                <button id="sync-account-select-none" class="mini-btn" type="button" ${busyAny ? "disabled" : ""}>${tHtml("清空")}</button>
              </div>
              <div class="sync-account-picker-list">
                ${state.accounts
                  .map((acc) => {
                    const key = `${acc.providerId}:${acc.uuid}`;
                    const checked = selectedKeySet.has(key.toLowerCase());
                    const providerLabel = memberProviderTag(acc.providerId);
                    const authLabel = acc.authState === "authenticated" ? t("已登录") : t("未登录");
                    const displayName = disambiguatedAccountName(acc, state.accounts);
                    const remarkText = (acc.remark ?? "").trim();
                    const maskedEmail = formatAccountEmail(acc.accountEmail, true);
                    const showEmail = Boolean(maskedEmail && maskedEmail !== displayName && (acc.accountEmail ?? "").trim() !== displayName);
                    return `
                      <label class="sync-account-pick-item">
                        <input class="sync-account-pick-cb" type="checkbox" data-account-key="${escapeHtml(key)}" ${checked ? "checked" : ""} ${busyAny ? "disabled" : ""} />
                        <span class="sync-account-pick-tag">${escapeHtml(providerLabel)}</span>
                        <span class="sync-account-pick-name">${escapeHtml(displayName)}</span>
                        ${remarkText ? `<span class="wx-remark-badge" title="${escapeHtml(remarkText)}">${escapeHtml(remarkText)}</span>` : ""}
                        ${showEmail ? `<span class="sync-account-pick-email" title="${escapeHtml(maskedEmail)}">${escapeHtml(maskedEmail)}</span>` : ""}
                        <span class="sync-account-pick-auth ${acc.authState === "authenticated" ? "ok" : ""}">${authLabel}</span>
                      </label>
                    `;
                  })
                  .join("")}
              </div>
            `
                : ""
            }
          </div>
        `
      : "";
  const tabBody =
    modal.tab === "lan"
      ? `
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("作为发送端（生成临时加密共享）")}</div>
            <label class="sync-relay-toggle">
              <input id="sync-relay-toggle" type="checkbox" ${modal.relayEnabled ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("启用 Cloudflare 加密中转通道（默认关闭，跨网或开代理时可选）")}</span>
            </label>
            ${
              modal.relayEnabled
                ? `
              <div class="sync-privacy-note">${tHtml("不收集任何用户数据：每次同步均在本地随机生成一次性 256-bit 密钥进行 AES-256-GCM 端到端加密，密钥仅包含在二维码/同步串中，绝不上传服务端；服务端仅临时暂存纯密文，无法解密，3 分钟或拉取完成后立即销毁。")}</div>
              <div class="sync-inline-row">
                <input id="sync-relay-url" class="modal-input" maxlength="260" placeholder="${tHtml("自建 Cloudflare Worker 地址（https://...）")}" value="${escapeHtml(modal.relayUrlDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <button id="sync-lan-start-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.lanShareBusy ? t("上传密文中...") : isRelayActive ? t("重新生成") : t("生成随机加密中转码")}</button>
              </div>
            `
                : `
              <div class="modal-hint">${tHtml("默认仅通过本地局域网点对点直连（3 分钟或最多 3 次拉取后自动关闭）。")}</div>
              <div class="sync-inline-row">
                <input id="sync-lan-share-pass" class="modal-input" maxlength="64" placeholder="${tHtml("同步口令（留空自动生成 6 位数字 PIN）")}" value="${escapeHtml(modal.lanSharePassDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <button id="sync-lan-start-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.lanShareBusy ? t("开启中...") : shareInfo && !isRelayActive ? t("重新开启") : t("开启共享")}</button>
              </div>
            `
            }
            ${
              shareInfo
                ? `
              <div class="sync-qr-wrap">
                <div class="sync-qr-box">${shareInfo.qrSvg}</div>
                <div class="sync-meta-grid">
                  <span class="sync-meta-label">${isRelayActive ? t("中转通道") : t("局域网地址")}</span>
                  <span class="sync-meta-val">${escapeHtml(shareInfo.address)}</span>
                  <span class="sync-meta-label">${isRelayActive ? t("端到端加密") : t("同步口令")}</span>
                  <span class="sync-meta-val">${escapeHtml(shareInfo.passphrase)}</span>
                  <span class="sync-meta-label">${tHtml("打包内容")}</span>
                  <span>${tHtml("{0} 个账号（含 {1} 个登录态）", shareInfo.accountCount, shareInfo.cookieAccountCount)}</span>
                  <span class="sync-meta-label">${isRelayActive ? t("销毁策略") : t("有效期")}</span>
                  <span>${tHtml("约 3 分钟 / 最多 {0} 次拉取{1}", shareInfo.maxDownloads, isRelayActive ? t("后自动销毁") : "")}</span>
                </div>
                <div class="sync-ops-row">
                  <button id="sync-lan-copy-uri-btn" class="mini-btn" type="button">${tHtml("复制同步串")}</button>
                  <button id="sync-lan-stop-btn" class="mini-btn danger-btn" type="button">${isRelayActive ? t("立即销毁并停止") : t("停止共享")}</button>
                </div>
              </div>
            `
                : ""
            }
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("作为接收端（扫码或输入同步串拉取）")}</div>
            ${
              isMobilePlatform(state.platform)
                ? `<button id="sync-lan-scan-btn" class="btn primary sync-scan-btn" type="button" ${busyAny ? "disabled" : ""}>${ICON_QR_SCAN}<span>${modal.lanScanBusy ? t("正在识别并同步...") : t("扫码直接同步")}</span></button>`
                : ""
            }
            <input id="sync-lan-pull-addr" class="modal-input" maxlength="512" placeholder="${tHtml("输入局域网地址或粘贴 maam-sync:// 同步串（支持局域网与中转码）")}" value="${escapeHtml(modal.lanPullAddrDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
            <div class="sync-inline-row">
              <input id="sync-lan-pull-pass" class="modal-input" maxlength="128" placeholder="${tHtml("口令或二维码自动填入的端到端密钥片段")}" value="${escapeHtml(modal.lanPullPassDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
              <button id="sync-lan-pull-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.lanPullBusy ? t("拉取中...") : t("拉取并合并")}</button>
            </div>
          </div>
        `
      : modal.tab === "webdav"
        ? (() => {
            const syncModal = modal;
            const qrDetailsHtml = (summaryText: string, showGen: boolean) => `
          <details class="sync-section sync-collapse-box" ${syncModal.cloudConfigQr ? "open" : ""}>
            <summary class="sync-collapse-summary">${summaryText}</summary>
            <div class="sync-collapse-body">
              <div class="modal-hint">${tHtml("二维码包含同步地址和加密后的凭据，长期令牌不会明文写入。导入前请在本机输入源设备使用的端到端加密口令。")}</div>
              <div class="sync-ops-row">
                ${showGen ? `<button id="sync-cloud-cfg-gen-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${syncModal.cloudConfigQrBusy ? t("生成中...") : t("生成配置二维码")}</button>` : ""}
                ${
                  isMobilePlatform(state.platform)
                    ? `<button id="sync-cloud-cfg-scan-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${syncModal.cloudConfigImportBusy ? t("识别中...") : t("扫码导入云配置")}</button>`
                    : ""
                }
              </div>
              ${
                syncModal.cloudConfigQr
                  ? `
                <div class="sync-qr-wrap">
                  <div class="sync-qr-box">${syncModal.cloudConfigQr.qrSvg}</div>
                  <div class="sync-ops-row">
                    <button id="sync-cloud-cfg-copy-btn" class="mini-btn" type="button">${tHtml("复制配置串")}</button>
                  </div>
                </div>
              `
                  : ""
              }
              <div class="sync-inline-row">
                <input id="sync-cloud-cfg-input" class="modal-input" maxlength="8192" placeholder="${tHtml("粘贴另一台设备生成的 maam-cloud-cfg://v2/... 配置串")}" value="${escapeHtml(syncModal.cloudConfigImportDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <button id="sync-cloud-cfg-import-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${syncModal.cloudConfigImportBusy ? t("导入中...") : t("导入并拉取同步")}</button>
              </div>
            </div>
          </details>
        `;
            const providerTabsHtml = `
            <div class="cloud-provider-tabs">
              <button class="cloud-provider-tab ${modal.cloudProvider === "self_hosted" ? "active" : ""}" data-cloud-provider="self_hosted" type="button" ${busyAny ? "disabled" : ""}>${tHtml("自建同步服务")}</button>
              <button class="cloud-provider-tab ${modal.cloudProvider === "webdav" ? "active" : ""}" data-cloud-provider="webdav" type="button" ${busyAny ? "disabled" : ""}>WebDAV</button>
            </div>
        `;
            if (modal.cloudProvider === "self_hosted") {
              const shLoggedIn =
                state.settings.webdav?.provider === "self_hosted" &&
                Boolean(state.settings.webdav?.authToken);
              const shStatus = state.selfHostedSyncStatus;
              const badgeClass = shStatus?.connected
                ? "online"
                : shStatus?.connecting
                  ? "connecting"
                  : "offline";
              const badgeLabel = shStatus?.connected
                ? t("已实时连接")
                : shStatus?.connecting
                  ? t("连接中...")
                  : t("未实时连接");
              const seqVal =
                shStatus?.latestSeq ?? state.settings.webdav?.syncEventsCursor ?? 0;
              const revokingId = modal.selfHostedRevokingId;
              const devicesHtml =
                modal.selfHostedDevicesOpen && modal.selfHostedDevices
                  ? `<div class="self-hosted-device-list">
                        ${
                          modal.selfHostedDevices.length === 0
                            ? `<div class="modal-hint">${tHtml("暂无其他设备记录")}</div>`
                            : modal.selfHostedDevices
                                .map(
                                  (dev) => `
                              <div class="self-hosted-device-row">
                                <div class="self-hosted-device-meta">
                                  <div class="self-hosted-device-name">${escapeHtml(dev.deviceName)} ${dev.current ? `<span class="self-hosted-badge online">${tHtml("本机")}</span>` : ""}</div>
                                  <div class="self-hosted-device-sub">${escapeHtml(dev.platform)} · ${escapeHtml(formatLocalDateTime(dev.lastSeenMs))}</div>
                                </div>
                                <button class="mini-btn danger" data-revoke-device="${escapeHtml(dev.deviceId)}" type="button" ${busyAny ? "disabled" : ""}>${revokingId === dev.deviceId ? t("处理中...") : t("踢出")}</button>
                              </div>
                            `
                                )
                                .join("")
                        }
                      </div>`
                  : "";
              if (shLoggedIn) {
                return `
          <div class="sync-section">
            ${providerTabsHtml}
            <div class="self-hosted-status-card">
              <div class="self-hosted-status-head">
                <div>
                  <div class="self-hosted-account-label">${tHtml("已登录：{0}", escapeHtml(state.settings.webdav?.username || "-"))}</div>
                  <div class="self-hosted-server-url">${escapeHtml(state.settings.webdav?.url || "")}</div>
                </div>
                <span class="self-hosted-badge ${badgeClass}">${escapeHtml(badgeLabel)} · seq #${seqVal}</span>
              </div>
              ${
                shStatus?.lastError
                  ? `<div class="modal-hint">${escapeHtml(tBackend(shStatus.lastError))}</div>`
                  : ""
              }
              ${
                state.settings.webdav?.lastSyncStatus
                  ? `<div class="modal-hint">${tHtml("最近同步：{0}{1}", escapeHtml(tBackend(state.settings.webdav.lastSyncStatus)), state.settings.webdav.lastSyncAtMs ? ` (${escapeHtml(formatLocalDateTime(state.settings.webdav.lastSyncAtMs))})` : "")}</div>`
                  : ""
              }
              <div class="sync-ops-row">
                <button id="sync-sh-pull-events-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedPullEventsBusy ? t("同步中...") : t("立即同步")}</button>
                <button id="sync-webdav-push-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavPushBusy ? t("上传中...") : t("上传快照")}</button>
                <button id="sync-sh-devices-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedDevicesBusy ? t("加载中...") : t("已登录设备")}</button>
                <button id="sync-sh-logout-btn" class="btn danger" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedLogoutBusy ? t("退出中...") : t("退出账号")}</button>
              </div>
              ${devicesHtml}
            </div>
            ${modal.webdavHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.webdavHint))}</div>` : ""}
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("实时同步与端到端加密设置")}</div>
            <label class="sync-relay-toggle">
              <input id="sync-sh-realtime" type="checkbox" ${modal.selfHostedRealtimeEnabled ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("开启 WebSocket 毫秒级实时推拉（消息 / 笔记 / 账号 / 附件）")}</span>
            </label>
            <div class="sync-inline-row">
              <input id="sync-webdav-sync-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("端到端加密口令（至少 4 位，本机加密不传服务端）")}" value="${escapeHtml(modal.webdavSyncPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <button id="sync-webdav-auto-save-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavAutoSaving ? t("保存中...") : t("保存设置")}</button>
            </div>
          </div>
          ${qrDetailsHtml(tHtml("跨设备一键绑定（二维码 / 配置串）"), true)}
        `;
              }
              return `
          <div class="sync-section">
            ${providerTabsHtml}
            <div class="modal-hint">${tHtml("连接你自己部署的同步服务端（Docker 或 Cloudflare），基于 WebSocket 实时同步群聊、单聊、笔记、账号与加密附件，服务端只存密文。")}</div>
            <input id="sync-webdav-url" class="modal-input" maxlength="512" placeholder="${tHtml("自建服务端地址（如 https://hub.example.com 或 http://127.0.0.1:8787）")}" value="${escapeHtml(modal.webdavUrlDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
            <div class="self-hosted-auth-card">
              <div class="self-hosted-mode-tabs">
                <button class="cloud-provider-tab ${modal.selfHostedAuthMode === "login" ? "active" : ""}" data-sh-auth-mode="login" type="button" ${busyAny ? "disabled" : ""}>${tHtml("登录已有账号")}</button>
                <button class="cloud-provider-tab ${modal.selfHostedAuthMode === "register" ? "active" : ""}" data-sh-auth-mode="register" type="button" ${busyAny ? "disabled" : ""}>${tHtml("注册新账号")}</button>
              </div>
              <div class="sync-inline-row">
                <input id="sync-webdav-user" class="modal-input" maxlength="64" placeholder="${tHtml("同步用户名（3~64 位）")}" value="${escapeHtml(modal.webdavUserDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <input id="sync-sh-pass" class="modal-input" type="password" maxlength="256" placeholder="${tHtml("账号登录密码（至少 6 位）")}" value="${escapeHtml(modal.selfHostedPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              </div>
              ${
                modal.selfHostedAuthMode === "register"
                  ? `<input id="sync-sh-invite" class="modal-input" maxlength="128" placeholder="${tHtml("注册邀请码（若服务端未设置 INVITE_CODE 可留空）")}" value="${escapeHtml(modal.selfHostedInviteDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />`
                  : ""
              }
              <input id="sync-sh-e2ee-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("端到端加密口令（至少 4 位，本机加密不传服务端）")}" value="${escapeHtml(modal.webdavSyncPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <div class="sync-ops-row">
                <button id="sync-sh-submit-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedAuthBusy ? t("连接中...") : modal.selfHostedAuthMode === "register" ? t("注册并连接同步") : t("登录并连接同步")}</button>
              </div>
            </div>
            ${modal.webdavHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.webdavHint))}</div>` : ""}
          </div>
          ${qrDetailsHtml(tHtml("已有设备？扫码或粘贴配置串快速接入"), false)}
        `;
            }
            return `
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("WebDAV 私有云配置")}</div>
            <div class="modal-hint">${tHtml("支持坚果云、Nextcloud、AList / OpenList、NAS 等标准 WebDAV，所有数据均在本机 AES-256-GCM 端到端加密后上传。")}</div>
            ${providerTabsHtml}
            <input id="sync-webdav-url" class="modal-input" maxlength="512" placeholder="${tHtml("WebDAV 地址（如 https://dav.jianguoyun.com/dav/diehao/）")}" value="${escapeHtml(modal.webdavUrlDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
            <div class="sync-inline-row">
              <input id="sync-webdav-user" class="modal-input" maxlength="128" placeholder="${tHtml("用户名 / 邮箱")}" value="${escapeHtml(modal.webdavUserDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
              <input id="sync-webdav-pass" class="modal-input" type="password" maxlength="256" placeholder="${tHtml("应用密码")}" value="${escapeHtml(modal.webdavPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
            </div>
            <div class="sync-inline-row">
              <input id="sync-webdav-filename" class="modal-input" maxlength="128" placeholder="${tHtml("同步文件名（默认 maam-sync.maam）")}" value="${escapeHtml(modal.webdavFilenameDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
              <button id="sync-webdav-test-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavTestBusy ? t("测试中...") : t("测试连接")}</button>
            </div>
            ${modal.webdavHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.webdavHint))}</div>` : ""}
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("端到端加密上传与合并")}</div>
            <input id="sync-webdav-sync-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("设置/输入端到端加密口令（至少 4 位，两端需一致）")}" value="${escapeHtml(modal.webdavSyncPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
            <div class="sync-ops-row">
              <button id="sync-webdav-push-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavPushBusy ? t("加密上传中...") : t("加密上传到云端")}</button>
              <button id="sync-webdav-pull-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavPullBusy ? t("拉取解密中...") : t("从云端拉取并合并")}</button>
            </div>
          </div>
          <div class="sync-section webdav-auto-box">
            <div class="sync-section-title">${tHtml("WebDAV 定时自动同步")}</div>
            <label class="sync-relay-toggle">
              <input id="sync-webdav-auto-enabled" type="checkbox" ${modal.webdavAutoEnabled ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("开启后台定时自动推送变更")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-webdav-auto-pull" type="checkbox" ${modal.webdavAutoPullStartup ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("应用启动时自动从云端拉取并合并")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-cloud-auto-push-auth" type="checkbox" ${modal.cloudAutoPushOnAuth ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("账号登录 / 导入 Cookie 后即时自动推送最新登录态")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-cloud-auto-pull-resume" type="checkbox" ${modal.cloudAutoPullOnResume ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("切回前台或切到失效账号时自动拉取云端最新登录态恢复")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-webdav-auto-proxy" type="checkbox" ${modal.webdavAutoIncludeProxy ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("自动同步中包含代理与代理池配置")}</span>
            </label>
            <div class="sync-inline-row">
              <label class="modal-desc" for="sync-webdav-auto-interval">${tHtml("定时同步间隔（分钟）")}</label>
              <select id="sync-webdav-auto-interval" class="modal-input webdav-interval-select" ${busyAny ? "disabled" : ""}>
                ${(() => {
                  const intervalMins = modal.webdavAutoIntervalMins;
                  return [5, 15, 30, 60]
                    .map(
                      (m) =>
                        `<option value="${m}" ${intervalMins === m ? "selected" : ""}>${tHtml("每 {0} 分钟", m)}</option>`
                    )
                    .join("");
                })()}
              </select>
              <button id="sync-webdav-auto-save-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavAutoSaving ? t("保存中...") : t("保存自动同步设置")}</button>
            </div>
            ${
              state.settings.webdav?.lastSyncStatus
                ? `<div class="modal-hint">${tHtml("最近同步：{0}{1}", escapeHtml(tBackend(state.settings.webdav.lastSyncStatus)), state.settings.webdav.lastSyncAtMs ? ` (${escapeHtml(formatLocalDateTime(state.settings.webdav.lastSyncAtMs))})` : "")}</div>`
                : ""
            }
          </div>
          ${qrDetailsHtml(tHtml("跨设备一键绑定（二维码 / 配置串）"), true)}
        `;
          })()
        : `
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("导出加密备份（.maam）")}</div>
            <div class="modal-hint">${tHtml("AES-256-GCM 端到端加密包含所有账号、时区、群聊与 Cookie 登录态（代理配置按上方开关决定）。")}</div>
            <div class="sync-inline-row">
              <input id="sync-file-export-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("设置加密口令（至少 4 位）")}" value="${escapeHtml(modal.fileExportPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <button id="sync-file-export-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.fileExportBusy ? t("导出中...") : t("导出备份")}</button>
            </div>
            ${
              exportRes
                ? `
              <div class="modal-hint">${tHtml("已加密 {0} 个账号（{1} 个含 Cookie）。{2}", exportRes.accountCount, exportRes.cookieAccountCount, exportRes.savedPath ? `<br/>${tHtml("已保存：")}<code>${escapeHtml(exportRes.savedPath)}</code>` : "")}</div>
              <div class="sync-ops-row">
                ${exportRes.downloadId != null ? `<button id="sync-file-reveal-btn" class="mini-btn" type="button">${tHtml("打开文件位置")}</button>` : ""}
                <button id="sync-file-download-btn" class="mini-btn" type="button">${tHtml("保存 .maam 文件")}</button>
                <button id="sync-file-copy-btn" class="mini-btn" type="button">${tHtml("复制密文")}</button>
              </div>
            `
                : ""
            }
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("导入并解密备份")}</div>
            <input id="sync-file-picker" class="sync-file-input" type="file" accept=".maam,.json,application/json,text/plain" ${busyAny ? "disabled" : ""} />
            ${modal.fileImportFileName ? `<div class="modal-hint">${tHtml("已读取文件：{0}", escapeHtml(modal.fileImportFileName))}</div>` : ""}
            <textarea id="sync-file-import-json" class="modal-textarea compact-cookie-textarea" rows="3" placeholder="${tHtml("或直接在此粘贴 .maam 加密备份全文")}" spellcheck="false" ${busyAny ? "disabled" : ""}>${escapeHtml(modal.fileImportJsonDraft)}</textarea>
            <div class="sync-inline-row">
              <input id="sync-file-import-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("输入备份时的解密口令")}" value="${escapeHtml(modal.fileImportPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <button id="sync-file-import-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.fileImportBusy ? t("导入中...") : t("解密并导入")}</button>
            </div>
          </div>
        `;
  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card sync-modal-card">
          <div class="modal-title">${tHtml("多端加密同步")}</div>
          <div class="sync-tabs">
            <button id="sync-tab-lan" class="sync-tab-btn ${modal.tab === "lan" ? "active" : ""}" type="button" ${busyAny ? "disabled" : ""}>${tHtml("扫码 / 局域网")}</button>
            <button id="sync-tab-webdav" class="sync-tab-btn ${modal.tab === "webdav" ? "active" : ""}" type="button" ${busyAny ? "disabled" : ""}>${tHtml("云端自动同步")}</button>
            <button id="sync-tab-file" class="sync-tab-btn ${modal.tab === "file" ? "active" : ""}" type="button" ${busyAny ? "disabled" : ""}>${tHtml("加密备份文件")}</button>
          </div>
          <label class="sync-relay-toggle">
            <input id="sync-include-proxy-toggle" type="checkbox" ${modal.includeProxy ? "checked" : ""} ${busyAny ? "disabled" : ""} />
            <span>${tHtml("同步、导出和导入时包含账号代理与代理池配置（默认关闭，跨设备传输时需在两端勾选）")}</span>
          </label>
          ${syncAccountPickerHtml}
          ${tabBody}
          ${
            summary
              ? `<div class="sync-summary-box">
                  <div>${tHtml("同步成功：新增 {0} 个账号，更新 {1} 个账号，写入 {2} 个登录态{3}{4}{5}", summary.addedAccounts, summary.updatedAccounts, summary.importedCookieAccounts, summary.mergedGroups > 0 ? t("，合并 {0} 个群聊", summary.mergedGroups) : "", (summary.mergedProxyPools ?? 0) > 0 ? t("，合并 {0} 个代理池", summary.mergedProxyPools ?? 0) : "", summary.skippedCookieAccounts > 0 ? t("（{0} 个 Cookie 写入跳过）", summary.skippedCookieAccounts) : "")}</div>
                  ${
                    (summary.keepReadyConflicts?.length ?? 0) > 0
                      ? `<div class="modal-hint" style="margin-top:6px;color:#b45309">${tHtml("部分账号的「保持就绪」因本机规则未启用：")}${escapeHtml((summary.keepReadyConflicts ?? []).join("；"))}</div>`
                      : ""
                  }
                </div>`
              : ""
          }
          ${modal.copyHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.copyHint))}</div>` : ""}
          ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
}
