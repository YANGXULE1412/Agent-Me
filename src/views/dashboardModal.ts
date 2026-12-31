import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { ModalMode } from "../state/uiTypes";
import type { DesktopMemorySummary, ManagerSnapshot, ProviderId } from "../types";
import {
  findAccountPageError,
  isMobilePlatform,
  localizeAccountAlias,
  localizeProviderShortName,
  sidebarAccountName,
} from "../utils/accountHelpers";
import { renderMonitorDiffHtml } from "../utils/monitorDiff";
import {
  buildSidebarQuotaSummary,
  formatCookieExpiry,
  formatLocalDateTime,
  renderQuotaTime,
  resolveAccountPresence,
  resolveQuotaState,
} from "../utils/quota";
import { collectDashboardAlertItems } from "../utils/search";

export function renderDashboardModalHtml(
  state: ManagerSnapshot,
  dModal: Extract<ModalMode, { kind: "dashboard" }>,
  overlayClass: string,
  memorySummary?: DesktopMemorySummary | null,
  memoryReleasing = false
): string {
  const enabledProvs = state.providers.filter((p) => p.enabled);
  const enabledSet = new Set(enabledProvs.map((p) => p.id));
  const provMap = new Map(enabledProvs.map((p) => [p.id, p]));
  const allAccs = state.accounts.filter((a) => enabledSet.has(a.providerId));
  const accByKey = new Map(allAccs.map((a) => [`${a.providerId}:${a.uuid}`, a]));
  const alerts = collectDashboardAlertItems(state);
  let availableCount = 0;
  let alertAccCount = 0;
  let expiringCookieCount = 0;

  for (const a of allAccs) {
    const pres = resolveAccountPresence(state, a);
    const err = findAccountPageError(state, a);
    const ck = formatCookieExpiry(a);
    if (a.authState === "authenticated" && !err && pres.state !== "limited") {
      availableCount += 1;
    } else {
      alertAccCount += 1;
    }
    if (ck && (ck.tone === "critical" || ck.tone === "expired")) {
      expiringCookieCount += 1;
    }
  }

  const filteredAccs = allAccs.filter((a) => {
    if (dModal.providerFilter !== "all" && a.providerId !== dModal.providerFilter) {
      return false;
    }
    const pres = resolveAccountPresence(state, a);
    const err = findAccountPageError(state, a);
    const ck = formatCookieExpiry(a);
    const hasIssue =
      a.authState !== "authenticated" ||
      Boolean(err) ||
      pres.state === "limited" ||
      (ck && (ck.tone === "critical" || ck.tone === "expired"));
    if (dModal.statusFilter === "alerts") return Boolean(hasIssue);
    if (dModal.statusFilter === "available") {
      return a.authState === "authenticated" && !err && pres.state !== "limited";
    }
    return true;
  });

  const activeTab = dModal.tab ?? "overview";
  const tasks = state.scheduledTasks ?? [];
  const extAgents = state.externalAgents ?? [];
  const taskTargetOptions = [
    ...allAccs.filter((a) => a.providerId !== "momo").map((a) => {
      const prov = provMap.get(a.providerId);
      return {
        providerId: a.providerId,
        uuid: a.uuid,
        label: `${prov ? localizeProviderShortName(prov) : a.providerId} · ${sidebarAccountName(a)}`,
      };
    }),
    ...extAgents.map((e) => ({
      providerId: (e.kind === "openai_api" ? "api" : "cli") as ProviderId,
      uuid: e.id,
      label: `${e.kind === "openai_api" ? "API" : "CLI"} · ${e.name}`,
    })),
  ];
  const targetNameMap = new Map(taskTargetOptions.map((o) => [`${o.providerId}:${o.uuid}`, o.label]));

  const overviewBodyHtml = `
      <div class="dash-kpi-grid">
        <div class="dash-kpi-card">
          <div class="dash-kpi-label">${tHtml("总账号")}</div>
          <div class="dash-kpi-val">${allAccs.length}</div>
        </div>
        <div class="dash-kpi-card ok">
          <div class="dash-kpi-label">${tHtml("可用账号")}</div>
          <div class="dash-kpi-val">${availableCount}</div>
        </div>
        <div class="dash-kpi-card ${alertAccCount > 0 ? "warn" : ""}">
          <div class="dash-kpi-label">${tHtml("限额 / 异常")}</div>
          <div class="dash-kpi-val">${alertAccCount}</div>
        </div>
        <div class="dash-kpi-card ${expiringCookieCount > 0 ? "danger" : ""}">
          <div class="dash-kpi-label">${tHtml("Cookie 临期/过期")}</div>
          <div class="dash-kpi-val">${expiringCookieCount}</div>
        </div>
      </div>
      ${
        alerts.length > 0
          ? `
            <div class="dash-alerts-box">
              <div class="dash-alerts-title">${tHtml("需要关注的账号 ({0})", alerts.length)}</div>
              <div class="dash-alerts-list">
                ${alerts
                  .map(
                    (al) => `
                  <div class="dash-alert-item">
                    <div class="dash-alert-info">
                      <span class="wx-brand-tag">${escapeHtml(al.providerName)}</span>
                      <span class="dash-alert-alias">${escapeHtml(sidebarAccountName(al.acc))}</span>
                      <span class="dash-alert-msg">${escapeHtml(al.issueText)}</span>
                    </div>
                    <div class="dash-alert-ops">
                      ${
                        al.replacement
                          ? `<button class="btn mini-test-btn primary" data-dash-switch-provider="${escapeHtml(al.replacement.providerId)}" data-dash-switch-uuid="${escapeHtml(al.replacement.uuid)}" type="button">${tHtml("一键切至「{0}」", escapeHtml(sidebarAccountName(al.replacement)))}</button>`
                          : `<button class="btn mini-test-btn" data-dash-switch-provider="${escapeHtml(al.acc.providerId)}" data-dash-switch-uuid="${escapeHtml(al.acc.uuid)}" type="button">${tHtml("去处理")}</button>`
                      }
                      <button class="btn mini-test-btn danger-outline" data-provider-id="${escapeHtml(al.acc.providerId)}" data-remove-uuid="${escapeHtml(al.acc.uuid)}" type="button">${tHtml("移除")}</button>
                    </div>
                  </div>
                `
                  )
                  .join("")}
              </div>
            </div>
          `
          : ""
      }
      <div class="dash-filters-row">
        <div class="dash-filter-group">
          <button class="wx-tool-chip ${dModal.statusFilter === "all" ? "active" : ""}" data-dash-status="all" type="button">${tHtml("全部状态")}</button>
          <button class="wx-tool-chip ${dModal.statusFilter === "available" ? "active" : ""}" data-dash-status="available" type="button">${tHtml("仅可用")}</button>
          <button class="wx-tool-chip ${dModal.statusFilter === "alerts" ? "active" : ""}" data-dash-status="alerts" type="button">${tHtml("仅告警 ({0})", alerts.length)}</button>
        </div>
        <div class="dash-filter-group">
          <button class="wx-tool-chip ${dModal.providerFilter === "all" ? "active" : ""}" data-dash-provider="all" type="button">${tHtml("全平台")}</button>
          ${enabledProvs
            .map(
              (p) =>
                `<button class="wx-tool-chip ${dModal.providerFilter === p.id ? "active" : ""}" data-dash-provider="${escapeHtml(p.id)}" type="button">${escapeHtml(localizeProviderShortName(p))}</button>`
            )
            .join("")}
        </div>
      </div>
      <div class="dash-table-wrap">
        ${
          filteredAccs.length === 0
            ? `<div class="modal-hint">${tHtml("当前筛选条件下暂无账号。")}</div>`
            : `<table class="dash-table dash-accounts">
                <thead>
                  <tr>
                    <th>${tHtml("平台 / 账号")}</th>
                    <th>${tHtml("登录态")}</th>
                    <th>${tHtml("额度 / 重置")}</th>
                    <th>${tHtml("Cookie 有效期")}</th>
                    <th>${tHtml("操作")}</th>
                  </tr>
                </thead>
                <tbody>
                  ${filteredAccs
                    .map((acc) => {
                      const prov = provMap.get(acc.providerId);
                      const pres = resolveAccountPresence(state, acc);
                      const quota = buildSidebarQuotaSummary(acc, pres, resolveQuotaState(acc));
                      const err = findAccountPageError(state, acc);
                      const ck = formatCookieExpiry(acc);
                      const resetText = quota?.resetText || pres.resetText;
                      const resetLabel = !resetText || /重置|\bresets?\b/i.test(resetText)
                        ? resetText
                        : t("重置: {0}", resetText);
                      const statusTxt =
                        acc.authState === "logged_out"
                          ? t("已失效")
                          : err
                            ? t("状态异常")
                            : pres.state === "limited"
                              ? t("已限额")
                              : t("正常");
                      const statusCls =
                        acc.authState === "logged_out" || err
                          ? "err"
                          : pres.state === "limited"
                            ? "warn"
                            : "ok";
                      return `
                        <tr>
                          <td>
                            <div class="dash-acc-cell">
                              <span class="wx-brand-tag">${escapeHtml(prov ? localizeProviderShortName(prov) : acc.providerId)}</span>
                              <span>${escapeHtml(sidebarAccountName(acc))}</span>
                            </div>
                          </td>
                          <td><span class="dash-status-pill ${statusCls}">${escapeHtml(statusTxt)}</span></td>
                          <td>
                            <div>${escapeHtml(quota?.wideText || (acc.quotaText ? tBackend(acc.quotaText) : "—"))}</div>
                            ${resetLabel ? `<div class="dash-sub-note">${escapeHtml(resetLabel)}</div>` : ""}
                            ${quota ? renderQuotaTime(acc) : ""}
                          </td>
                          <td data-label="${tHtml("Cookie 有效期")}"><span class="dash-cookie-pill ${ck?.tone ?? "normal"}">${escapeHtml(ck?.shortText ?? (acc.authState === "logged_out" ? t("未登录") : t("有效/未知")))}</span></td>
                          <td>
                            <div class="dash-ops-cell">
                              <button class="mini-btn" data-dash-switch-provider="${escapeHtml(acc.providerId)}" data-dash-switch-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("切换")}</button>
                              <button class="mini-btn" data-open-health-check-provider="${escapeHtml(acc.providerId)}" data-open-health-check-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("体检")}</button>
                              <button class="mini-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除")}</button>
                            </div>
                          </td>
                        </tr>
                      `;
                    })
                    .join("")}
                </tbody>
              </table>`
        }
      </div>
    `;

  const metricsSummary = dModal.usageMetrics;
  const totalRate =
    metricsSummary && metricsSummary.totalCalls > 0
      ? Math.round((metricsSummary.totalSuccess / metricsSummary.totalCalls) * 100)
      : 0;
  const metricsBodyHtml = `
      <div class="dash-kpi-grid">
        <div class="dash-kpi-card">
          <div class="dash-kpi-label">${tHtml("7天总调用")}</div>
          <div class="dash-kpi-val">${metricsSummary?.totalCalls ?? 0}</div>
        </div>
        <div class="dash-kpi-card ok">
          <div class="dash-kpi-label">${tHtml("综合成功率")}</div>
          <div class="dash-kpi-val">${metricsSummary && metricsSummary.totalCalls > 0 ? `${totalRate}%` : "—"}</div>
        </div>
        <div class="dash-kpi-card">
          <div class="dash-kpi-label">${tHtml("平均响应耗时")}</div>
          <div class="dash-kpi-val">${metricsSummary && metricsSummary.totalCalls > 0 ? `${(metricsSummary.avgLatencyMs / 1000).toFixed(1)}s` : "—"}</div>
        </div>
        <div class="dash-kpi-card">
          <div class="dash-kpi-label">${tHtml("活跃账号数")}</div>
          <div class="dash-kpi-val">${metricsSummary?.rows.length ?? 0}</div>
        </div>
      </div>
      ${
        !dModal.metricsLoading && metricsSummary && metricsSummary.rows.length > 0
          ? (() => {
              const topRows = metricsSummary.rows.slice(0, 6);
              const maxCalls = Math.max(1, ...topRows.map((r) => r.callCount));
              const rowH = 30;
              const padY = 8;
              const chartH = topRows.length * rowH + padY * 2;
              const barMaxW = 300;
              const barX = 165;
              const barsSvg = topRows
                .map((row, idx) => {
                  const prov = provMap.get(row.providerId);
                  const provShort = prov ? localizeProviderShortName(prov) : row.providerId;
                  const rowAcc = accByKey.get(`${row.providerId}:${row.accountUuid}`);
                  const fullName = `${provShort} · ${rowAcc ? sidebarAccountName(rowAcc) : localizeAccountAlias(row.alias)}`;
                  const labelTxt = fullName.length > 18 ? `${fullName.slice(0, 17)}…` : fullName;
                  const fillW = Math.max(8, Math.round((row.callCount / maxCalls) * barMaxW));
                  const y = padY + idx * rowH;
                  const statTxt = `${row.callCount} ${t("次")} · ${(row.avgLatencyMs / 1000).toFixed(1)}s`;
                  return `
                    <g>
                      <title>${escapeHtml(fullName)}: ${escapeHtml(statTxt)}</title>
                      <text x="4" y="${y + 18}" class="dash-svg-label">${escapeHtml(labelTxt)}</text>
                      <rect x="${barX}" y="${y + 6}" width="${barMaxW}" height="14" rx="7" class="dash-svg-track" />
                      <rect x="${barX}" y="${y + 6}" width="${fillW}" height="14" rx="7" fill="url(#dashSvgGrad)" />
                      <text x="${barX + barMaxW + 10}" y="${y + 17}" class="dash-svg-val">${escapeHtml(statTxt)}</text>
                    </g>
                  `;
                })
                .join("");
              return `
                <div class="dash-svg-chart-card">
                  <div class="dash-svg-chart-title">${tHtml("近 7 天调用趋势分布（Top {0}）", topRows.length)}</div>
                  <svg class="dash-svg-chart" viewBox="0 0 600 ${chartH}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${tHtml("近 7 天调用趋势图表")}">
                    <defs>
                      <linearGradient id="dashSvgGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                        <stop offset="0%" stop-color="#3b82f6" />
                        <stop offset="100%" stop-color="#10b981" />
                      </linearGradient>
                    </defs>
                    ${barsSvg}
                  </svg>
                </div>
              `;
            })()
          : ""
      }
      <div class="dash-table-wrap">
        ${
          dModal.metricsLoading
            ? `<div class="modal-hint">${tHtml("正在统计最近 7 天多账号调用数据...")}</div>`
            : !metricsSummary || metricsSummary.rows.length === 0
              ? `<div class="modal-hint">${tHtml("近 7 天暂无通过协议直连、群聊或定时任务产生的调用记录。发送单聊/群聊消息后这里会自动统计排行。")}</div>`
              : `<table class="dash-table">
                  <thead>
                    <tr>
                      <th>#</th>
                      <th>${tHtml("平台 / 账号")}</th>
                      <th>${tHtml("调用次数")}</th>
                      <th>${tHtml("成功率")}</th>
                      <th>${tHtml("平均 / 峰值耗时")}</th>
                      <th>${tHtml("最近活跃")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    ${metricsSummary.rows
                      .map((row, idx) => {
                        const prov = provMap.get(row.providerId);
                        const rowAcc = accByKey.get(`${row.providerId}:${row.accountUuid}`);
                        const rate = row.callCount > 0 ? Math.round((row.successCount / row.callCount) * 100) : 0;
                        return `
                          <tr>
                            <td><span class="dash-rank-badge ${idx < 3 ? "top" : ""}">${idx + 1}</span></td>
                            <td>
                              <div class="dash-acc-cell">
                                <span class="wx-brand-tag">${escapeHtml(prov ? localizeProviderShortName(prov) : row.providerId)}</span>
                                <span>${escapeHtml(rowAcc ? sidebarAccountName(rowAcc) : localizeAccountAlias(row.alias))}</span>
                              </div>
                            </td>
                            <td><strong>${row.callCount}</strong></td>
                            <td>
                              <span class="dash-metrics-bar-wrap"><span class="dash-metrics-bar-fill" style="width:${rate}%"></span></span>
                              <span>${rate}%</span>
                            </td>
                            <td>${(row.avgLatencyMs / 1000).toFixed(2)}s / ${(row.maxLatencyMs / 1000).toFixed(2)}s</td>
                            <td>${escapeHtml(formatLocalDateTime(row.lastUsedAtMs))}</td>
                          </tr>
                        `;
                      })
                      .join("")}
                  </tbody>
                </table>`
        }
      </div>
    `;

  const tf = dModal.taskForm as
    | (NonNullable<Extract<ModalMode, { kind: "dashboard" }>["taskForm"]> & { notifyImChannels?: boolean })
    | null
    | undefined;
  const isMonitorForm = Boolean(
    tf && ((tf.monitorUrl !== null && tf.monitorUrl !== undefined) || tf.accountUuid === "builtin_monitor")
  );
  const formTargetOptions = isMonitorForm && tf
    ? [
        {
          providerId: tf.providerId || ("muse" as ProviderId),
          uuid: "builtin_monitor",
          label: t("内置浏览器巡检（自动选可用 AI）"),
        },
        ...taskTargetOptions,
      ]
    : taskTargetOptions;
  const taskFormHtml = tf
    ? `
        <div class="dash-task-form">
          <div class="dash-task-head">
            <span class="dash-task-title">${tf.id ? tHtml("编辑定时任务") : tHtml("新建定时任务")}</span>
            <button id="dash-task-cancel-btn" class="mini-btn" type="button">${tHtml("取消")}</button>
          </div>
          <div class="dash-task-form-grid">
            <input id="dash-task-title-input" class="modal-input" maxlength="60" placeholder="${tHtml("任务名称（如：每日AI早报巡检）")}" value="${escapeHtml(tf.title)}" />
            <select id="dash-task-account-select" class="modal-input">
              ${
                formTargetOptions.length === 0
                  ? `<option value="">${tHtml("暂无可选账号")}</option>`
                  : formTargetOptions
                      .map(
                        (opt) =>
                          `<option value="${escapeHtml(`${opt.providerId}::${opt.uuid}`)}" ${opt.providerId === tf.providerId && opt.uuid === tf.accountUuid ? "selected" : ""}>${escapeHtml(opt.label)}</option>`
                      )
                      .join("")
              }
            </select>
          </div>
          ${
            isMonitorForm
              ? `<input id="dash-task-monitor-url-input" class="modal-input" type="url" maxlength="2048" style="margin-bottom:8px" placeholder="${tHtml("监控网页地址（如 https://example.com）")}" value="${escapeHtml(tf.monitorUrl ?? "")}" />`
              : ""
          }
          <div class="dash-task-form-grid">
            <select id="dash-task-kind-select" class="modal-input">
              <option value="daily" ${tf.scheduleKind === "daily" ? "selected" : ""}>${tHtml("每天定时执行")}</option>
              <option value="interval" ${tf.scheduleKind === "interval" ? "selected" : ""}>${tHtml("按固定间隔重复")}</option>
            </select>
            ${
              tf.scheduleKind === "daily"
                ? `<div class="dash-ops-cell">
                     <input id="dash-task-hour-input" class="modal-input settings-num-inline" type="number" min="0" max="23" value="${tf.hour}" />
                     <span>:</span>
                     <input id="dash-task-min-input" class="modal-input settings-num-inline" type="number" min="0" max="59" value="${String(tf.minute).padStart(2, "0")}" />
                   </div>`
                : `<div class="dash-ops-cell">
                     <span>${tHtml("每")}</span>
                     <input id="dash-task-every-input" class="modal-input settings-num-inline" type="number" min="1" max="10080" value="${tf.everyMins}" />
                     <span>${tHtml("分钟")}</span>
                   </div>`
            }
          </div>
          <textarea id="dash-task-prompt-input" class="modal-textarea" rows="3" placeholder="${tHtml("输入到点自动发给该账号的提示词指令...")}">${escapeHtml(tf.prompt)}</textarea>
          ${
            isMonitorForm
              ? `<input id="dash-task-condition-input" class="modal-input" maxlength="240" style="margin-top:8px" placeholder="${tHtml("AI 语义过滤条件（可选，如：仅当价格低于 3000 或发布重大更新时提醒）")}" value="${escapeHtml(tf.monitorCondition ?? "")}" />`
              : ""
          }
          <div class="dash-ops-cell" style="justify-content:space-between">
            <div class="dash-ops-cell" style="gap:14px;flex-wrap:wrap">
              <label style="display:inline-flex;align-items:center;gap:5px;font-size:12px">
                <input id="dash-task-failover-chk" type="checkbox" ${tf.autoFailoverOnLimit ? "checked" : ""} />
                <span>${tHtml("限额时自动切备用号")}</span>
              </label>
              <label style="display:inline-flex;align-items:center;gap:5px;font-size:12px">
                <input id="dash-task-notify-chk" type="checkbox" ${tf.notifyOnFinish ? "checked" : ""} />
                <span>${tHtml("完成后通知提醒")}</span>
              </label>
              ${
                isMonitorForm
                  ? `<label style="display:inline-flex;align-items:center;gap:5px;font-size:12px">
                       <input id="dash-task-notify-im-chk" type="checkbox" ${tf.notifyImChannels ? "checked" : ""} />
                       <span>${tHtml("变化时推送至微信 / QQ")}</span>
                     </label>`
                  : ""
              }
            </div>
            <button id="dash-task-save-btn" class="btn primary" type="button">${tHtml("保存任务")}</button>
          </div>
          ${dModal.taskError ? `<div class="update-error-box">${escapeHtml(tBackend(dModal.taskError))}</div>` : ""}
        </div>
      `
    : "";

  const tasksBodyHtml = `
      ${taskFormHtml}
      ${
        dModal.taskError && !tf
          ? `<div class="update-error-box" style="margin-bottom:10px">${escapeHtml(tBackend(dModal.taskError))}</div>`
          : ""
      }
      <div class="dash-table-wrap">
        ${
          tasks.length === 0
            ? `<div class="modal-hint">${tHtml("暂无定时巡检任务，点击右上角「+ 新建定时任务」可设置每天定时自动汇报或定时保活巡检。")}</div>`
            : tasks
                .map((task) => {
                  const schedLabel =
                    task.schedule.kind === "daily"
                      ? t("每天 {0}:{1}", String(task.schedule.hour).padStart(2, "0"), String(task.schedule.minute).padStart(2, "0"))
                      : t("每 {0} 分钟", task.schedule.everyMins);
                  const targetLabel =
                    task.accountUuid === "builtin_monitor"
                      ? t("内置浏览器巡检")
                      : (targetNameMap.get(`${task.providerId}:${task.accountUuid}`) ?? `${task.providerId}`);
                  const busyRun = dModal.taskBusyId === task.id;
                  const statusBadgeCls =
                    task.lastStatus === "error"
                      ? "err"
                      : task.lastStatus === "failover_ok" || task.lastStatus === "changed"
                        ? "warn"
                        : "ok";
                  const statusBadgeLabel =
                    task.lastStatus === "failover_ok"
                      ? t("备用号完成")
                      : task.lastStatus === "changed"
                        ? t("发现更新")
                        : task.lastStatus === "filtered"
                          ? t("AI 已过滤")
                          : task.lastStatus === "ok"
                            ? t("成功")
                            : t("失败");
                  const isMonitor = Boolean(task.monitorUrl && task.monitorUrl.trim());
                  const diffExpanded = isMonitor && dModal.expandedMonitorDiffId === task.id;
                  return `
                    <div class="dash-task-card">
                      <div class="dash-task-head">
                        <div class="dash-task-title-group">
                          <span class="dash-task-title">${escapeHtml(task.title)}</span>
                          ${isMonitor ? `<span class="wx-brand-tag">${tHtml("网页巡检")}</span>` : ""}
                          ${isMonitor && task.monitorCondition ? `<span class="wx-brand-tag" title="${escapeHtml(task.monitorCondition)}">${tHtml("AI 过滤")}</span>` : ""}
                          <span class="wx-brand-tag">${escapeHtml(schedLabel)}</span>
                          <span class="dash-status-pill ${task.enabled ? "ok" : "warn"}">${task.enabled ? tHtml("运行中") : tHtml("已暂停")}</span>
                          ${task.lastStatus ? `<span class="dash-status-pill ${statusBadgeCls}">${escapeHtml(statusBadgeLabel)}</span>` : ""}
                        </div>
                        <div class="dash-ops-cell">
                          ${isMonitor && (task.lastExcerpt || task.prevExcerpt) ? `<button class="mini-btn" data-dash-task-diff="${escapeHtml(task.id)}" type="button">${diffExpanded ? tHtml("收起对比") : tHtml("变化对比")}</button>` : ""}
                          <button class="mini-btn" data-dash-task-run="${escapeHtml(task.id)}" type="button" ${busyRun ? "disabled" : ""}>${busyRun ? tHtml("执行中...") : tHtml("立即执行")}</button>
                          <button class="mini-btn" data-dash-task-toggle="${escapeHtml(task.id)}" type="button" ${busyRun ? "disabled" : ""}>${task.enabled ? tHtml("暂停") : tHtml("启用")}</button>
                          <button class="mini-btn" data-dash-task-edit="${escapeHtml(task.id)}" type="button" ${busyRun ? "disabled" : ""}>${tHtml("编辑")}</button>
                          <button class="mini-btn danger" data-dash-task-delete="${escapeHtml(task.id)}" type="button" ${busyRun ? "disabled" : ""}>${tHtml("删除")}</button>
                        </div>
                      </div>
                      <div class="dash-task-meta">
                        ${
                          isMonitor
                            ? `<span>${tHtml("网址：{0}", escapeHtml((task.monitorUrl || "").slice(0, 72) + ((task.monitorUrl || "").length > 72 ? "…" : "")))}</span>${task.notifyImChannels ? `<span>${tHtml("同步推送微信/QQ")}</span>` : ""}`
                            : `<span>${tHtml("目标：{0}", escapeHtml(targetLabel))}</span><span>${tHtml("指令：{0}", escapeHtml(task.prompt.slice(0, 68) + (task.prompt.length > 68 ? "…" : "")))}</span>`
                        }
                        ${task.lastRunAtMs ? `<span>${tHtml("上次：{0}", escapeHtml(formatLocalDateTime(task.lastRunAtMs)))}</span>` : ""}
                      </div>
                      ${task.lastSummary ? `<div class="modal-hint">${escapeHtml(task.lastSummary)}</div>` : ""}
                      ${
                        diffExpanded
                          ? `<div class="dash-monitor-diff-box">${renderMonitorDiffHtml(task.prevExcerpt ?? "", task.lastExcerpt ?? "")}</div>`
                          : ""
                      }
                    </div>
                  `;
                })
                .join("")
        }
      </div>
    `;

  const rightActionHtml =
    activeTab === "overview"
      ? `<button id="dash-refresh-all-btn" class="btn primary" type="button" ${dModal.refreshingAll ? "disabled" : ""}>${dModal.refreshingAll ? t("刷新中...") : t("刷新全部额度")}</button>`
      : activeTab === "metrics"
        ? `<button id="dash-metrics-refresh-btn" class="btn primary" type="button" ${dModal.metricsLoading ? "disabled" : ""}>${dModal.metricsLoading ? t("统计中...") : t("刷新统计")}</button>`
        : `<div class="dash-head-actions-group">
               <button id="dash-monitor-new-btn" class="btn" type="button">${tHtml("+ 网页巡检")}</button>
               <button id="dash-task-new-btn" class="btn primary" type="button">${tHtml("+ 新建定时任务")}</button>
             </div>`;

  const desktopMemoryBarHtml =
    !isMobilePlatform(state.platform) && memorySummary
      ? `
        <div class="dash-memory-bar">
          <span class="wx-memory-summary-text">${escapeHtml(
            t(
              "热网页 {0} · 可释放 {1} · 常驻 {2} · 代理监听 {3}",
              memorySummary.warmViewCount,
              memorySummary.idleReleasableCount,
              memorySummary.keepReadyCount,
              memorySummary.activeSidecarListeners
            )
          )}</span>
          <button id="dash-memory-release-btn" class="mini-btn" type="button" ${memoryReleasing || memorySummary.idleReleasableCount === 0 ? "disabled" : ""}>${memoryReleasing ? tHtml("释放中…") : tHtml("释放闲置网页")}</button>
        </div>
      `
      : "";

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card dashboard-modal-card">
          <div class="dash-head-row">
            <div>
              <div class="modal-title">${tHtml("AgentMe 总览与调度看板")}</div>
              <div class="modal-desc">${tHtml("软件内实时监控全平台额度、7 天调用速度排行与单号定时巡检任务。")}</div>
            </div>
            ${rightActionHtml}
          </div>
          ${desktopMemoryBarHtml}
          <div class="dash-tabs-bar" role="tablist">
            <button class="dash-tab-btn ${activeTab === "overview" ? "active" : ""}" data-dash-tab="overview" type="button">${tHtml("额度与状态")}</button>
            <button class="dash-tab-btn ${activeTab === "metrics" ? "active" : ""}" data-dash-tab="metrics" type="button">${tHtml("7天统计排行")}</button>
            <button class="dash-tab-btn ${activeTab === "tasks" ? "active" : ""}" data-dash-tab="tasks" type="button">${tHtml("定时任务 ({0})", tasks.length)}</button>
          </div>
          ${activeTab === "overview" ? overviewBodyHtml : activeTab === "metrics" ? metricsBodyHtml : tasksBodyHtml}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn primary" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
}
