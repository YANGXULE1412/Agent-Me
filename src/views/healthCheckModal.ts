import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type {
  AccountHealthCheckReport,
  AccountRecord,
  HealthCheckStage,
  HealthCheckStageId,
  HealthCheckSuggestedAction,
} from "../types";
import { formatShortTime, sidebarAccountName } from "../utils/accountHelpers";

export const DEFAULT_HEALTH_CHECK_STAGES: ReadonlyArray<{
  id: HealthCheckStageId;
  titleKey: string;
}> = [
  { id: "proxy_tunnel", titleKey: "代理隧道" },
  { id: "target_reachability", titleKey: "目标站可达" },
  { id: "cookie_vault", titleKey: "Cookie 与保险库" },
  { id: "protocol_quota", titleKey: "协议与额度" },
];

export function healthCheckSuggestedActionLabel(action: HealthCheckSuggestedAction): string {
  switch (action) {
    case "switch_node":
      return t("一键切健康节点");
    case "restore_vault":
      return t("从保险库恢复");
    case "relogin":
      return t("重新登录");
    case "refresh_quota":
      return t("刷新额度");
  }
}

function stageStatusMeta(
  status: HealthCheckStage["status"] | "running" | "pending"
): { cls: string; icon: string; label: string } {
  switch (status) {
    case "ok":
      return { cls: "is-ok", icon: "✓", label: t("正常") };
    case "warn":
      return { cls: "is-warn", icon: "!", label: t("警告") };
    case "error":
      return { cls: "is-error", icon: "✕", label: t("异常") };
    case "skipped":
      return { cls: "is-skipped", icon: "–", label: t("跳过") };
    case "running":
      return { cls: "is-running", icon: "…", label: t("检测中…") };
    default:
      return { cls: "is-pending", icon: "·", label: t("等待检测") };
  }
}

function overallStatusMeta(
  overall: AccountHealthCheckReport["overall"] | null,
  running: boolean,
  hasError: boolean
): { cls: string; label: string } {
  if (running) return { cls: "is-running", label: t("检测中…") };
  if (hasError || overall === "error") return { cls: "is-error", label: t("发现异常") };
  if (overall === "warn") return { cls: "is-warn", label: t("存在告警") };
  if (overall === "ok") return { cls: "is-ok", label: t("体检通过") };
  return { cls: "is-pending", label: t("等待检测") };
}

export function buildHealthCheckModalHtml(
  acc: Pick<AccountRecord, "providerId" | "uuid" | "alias" | "agentName" | "remark"> | null,
  report: AccountHealthCheckReport | null,
  running: boolean,
  error?: string | null
): string {
  const displayName = acc
    ? sidebarAccountName(acc as AccountRecord)
    : report
      ? `${report.providerId}:${report.uuid.slice(0, 6)}`
      : "";
  const providerId = acc?.providerId ?? report?.providerId ?? "";
  const uuid = acc?.uuid ?? report?.uuid ?? "";
  const remark = acc?.remark?.trim() ?? "";
  const overall = overallStatusMeta(report?.overall ?? null, running, Boolean(error));

  const stageById = new Map<HealthCheckStageId, HealthCheckStage>();
  for (const s of report?.stages ?? []) {
    stageById.set(s.id, s);
  }

  const stageRowsHtml = DEFAULT_HEALTH_CHECK_STAGES.map((def, idx) => {
    const stage = stageById.get(def.id);
    const statusKey = stage ? stage.status : running ? "running" : "pending";
    const meta = stageStatusMeta(statusKey);
    const titleText = stage?.title?.trim() ? tBackend(stage.title) : t(def.titleKey);
    const detailText = stage?.detail?.trim()
      ? tBackend(stage.detail)
      : running
        ? t("检测中…")
        : t("等待检测");
    const latencyHtml =
      typeof stage?.latencyMs === "number" && Number.isFinite(stage.latencyMs)
        ? `<span class="hc-stage-latency">${Math.max(0, Math.round(stage.latencyMs))} ms</span>`
        : "";
    const fixAction = !running ? stage?.suggestedAction ?? null : null;
    const fixBtnHtml = fixAction
      ? `<button type="button" class="btn hc-fix-btn" data-health-fix="${escapeHtml(fixAction)}" data-health-provider="${escapeHtml(providerId)}" data-health-uuid="${escapeHtml(uuid)}">${escapeHtml(healthCheckSuggestedActionLabel(fixAction))}</button>`
      : "";

    return `
      <div class="hc-stage-card ${meta.cls}" data-health-stage="${escapeHtml(def.id)}">
        <div class="hc-stage-step" aria-hidden="true">
          <span class="hc-stage-num">${idx + 1}</span>
          <span class="hc-stage-icon">${meta.icon}</span>
        </div>
        <div class="hc-stage-main">
          <div class="hc-stage-head">
            <span class="hc-stage-title">${escapeHtml(titleText)}</span>
            <div class="hc-stage-badges">
              ${latencyHtml}
              <span class="hc-stage-status ${meta.cls}">${escapeHtml(meta.label)}</span>
            </div>
          </div>
          <div class="hc-stage-detail">${escapeHtml(detailText)}</div>
          ${fixBtnHtml ? `<div class="hc-stage-actions">${fixBtnHtml}</div>` : ""}
        </div>
      </div>
    `;
  }).join("");

  const checkedAtHtml =
    report && report.checkedAtMs > 0
      ? `<span class="hc-checked-at">${escapeHtml(t("体检时间：{0}", formatShortTime(report.checkedAtMs)))}</span>`
      : "";

  return `
    <div class="modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="health-check-modal-title">
      <div class="modal-card health-check-modal">
        <div class="modal-header hc-modal-header">
          <div class="hc-header-main">
            <h2 id="health-check-modal-title">${tHtml("账号一键体检与修复")}</h2>
            <div class="hc-account-meta">
              ${displayName ? `<span class="hc-account-name">${escapeHtml(displayName)}</span>` : ""}
              ${providerId ? `<span class="hc-provider-pill">${escapeHtml(providerId)}</span>` : ""}
              ${remark ? `<span class="wx-remark-badge">${escapeHtml(remark)}</span>` : ""}
              <span class="hc-overall-pill ${overall.cls}">${escapeHtml(overall.label)}</span>
            </div>
          </div>
          <button type="button" class="ghost-icon-btn" id="modal-cancel-btn" aria-label="${tHtml("关闭")}">×</button>
        </div>

        <div class="modal-body hc-modal-body">
          ${
            running
              ? `<div class="hc-banner is-running">${tHtml("正在逐项检测代理隧道、目标站连通性、Cookie 与协议状态…")}</div>`
              : ""
          }
          ${
            error
              ? `<div class="hc-banner is-error">${tHtml("体检失败")}：${escapeHtml(tBackend(error))}</div>`
              : ""
          }
          <div class="hc-pipeline" role="list">
            ${stageRowsHtml}
          </div>
        </div>

        <div class="modal-footer hc-modal-footer">
          <div class="hc-footer-meta">${checkedAtHtml}</div>
          <div class="hc-footer-actions">
            <button type="button" class="btn" id="health-check-rerun-btn" data-health-provider="${escapeHtml(providerId)}" data-health-uuid="${escapeHtml(uuid)}" ${running ? "disabled" : ""}>${tHtml("重新体检")}</button>
            <button type="button" class="btn primary" id="health-check-close-btn">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    </div>
  `;
}
