import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type {
  AccountPresenceState,
  CookieExpiryDisplay,
  CookieExpiryTone,
  QuotaStatus,
  SidebarQuotaSummary,
  SidebarQuotaTone,
} from "../state/uiTypes";
import type { AccountRecord, ManagerSnapshot, QuotaDetail } from "../types";
import { findAccountPageError } from "./accountHelpers";

export function splitQuotaValue(raw: string): { main: string; note: string | null } {
  const m = raw.trim().match(/^(.*?)\s*[（(]([^）)]+)[）)]\s*$/);
  if (m && m[1].trim()) {
    return { main: m[1].trim(), note: m[2].trim() };
  }
  return { main: raw.trim(), note: null };
}

export function resolveQuotaState(acc: AccountRecord): {
  status: QuotaStatus;
  label: string;
  extraDepleted: boolean;
  usingExtra?: boolean;
} {
  if (acc.quotaDetail) {
    const d = acc.quotaDetail;
    const planUsed = d.planUsedPercent;
    const planVal = d.planValue || "";
    const planDepleted =
      (planUsed !== null && planUsed >= 100) ||
      planVal.includes("用尽") ||
      planVal.includes("DEPLETED");
    const planLow =
      !planDepleted &&
      ((planUsed !== null && planUsed >= 85) ||
        planVal.includes("偏低") ||
        planVal.includes("LOW"));
    const hasExtra = Boolean(d.extraLabel || d.extraValue || typeof d.extraUsedPercent === "number");
    const extraUsed = d.extraUsedPercent;
    const extraVal = d.extraValue || "";
    const extraDepleted =
      hasExtra &&
      ((extraUsed !== null && extraUsed >= 100) ||
        extraVal.includes("用尽") ||
        extraVal.includes("耗尽") ||
        extraVal.includes("DEPLETED") ||
        /剩余\s*0(\s|个|口|$)/.test(extraVal));
    const extraLow =
      hasExtra &&
      !extraDepleted &&
      ((extraUsed !== null && extraUsed >= 85) ||
        extraVal.includes("偏低") ||
        extraVal.includes("LOW"));
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));

    if (extraIsCap) {
      if (planDepleted) {
        return {
          status: "critical",
          label: /5小时|5h/i.test(d.planLabel) ? t("已限额") : t("日满"),
          extraDepleted,
        };
      }
      if (extraDepleted) {
        return {
          status: "critical",
          label: d.extraLabel && /周|weekly/i.test(d.extraLabel) ? t("周满") : t("月满"),
          extraDepleted,
        };
      }
      if (planLow || extraLow) {
        return { status: "low", label: t("偏低"), extraDepleted };
      }
      return { status: "normal", label: "", extraDepleted };
    }

    if (planDepleted) {
      if (!hasExtra || extraDepleted) {
        return { status: "critical", label: t("用尽"), extraDepleted };
      }
      if (extraLow) {
        return { status: "low", label: t("偏低"), extraDepleted, usingExtra: true };
      }
      return { status: "extra", label: t("用额外"), extraDepleted, usingExtra: true };
    }
    if (planLow) {
      if (!hasExtra || extraDepleted) {
        return { status: "low", label: t("偏低"), extraDepleted };
      }
      return { status: "normal", label: "", extraDepleted };
    }
    return { status: "normal", label: "", extraDepleted };
  }

  if (acc.quotaPercent === 0 || Boolean(acc.quotaText?.includes("用尽"))) {
    return { status: "critical", label: t("用尽"), extraDepleted: false };
  }
  if (
    (typeof acc.quotaPercent === "number" && acc.quotaPercent <= 15) ||
    Boolean(acc.quotaText?.includes("偏低"))
  ) {
    return { status: "low", label: t("偏低"), extraDepleted: false };
  }
  return { status: "normal", label: "", extraDepleted: false };
}

export function scoreAccountAvailability(
  acc: AccountRecord,
  pageError?: string | null
): {
  tier: number;
  score: number;
  available: boolean;
} {
  if (acc.authState === "logged_out" || pageError) {
    return { tier: 0, score: -1, available: false };
  }
  const q = resolveQuotaState(acc);
  if (q.status === "critical") {
    return { tier: 1, score: 0, available: false };
  }
  const d = acc.quotaDetail;
  if (d) {
    if (d.planUsedPercent === null && /无限|UNLIMITED/i.test(d.planValue)) {
      return { tier: 6, score: 100, available: true };
    }
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));
    if (q.usingExtra) {
      const extraRem =
        typeof d.extraUsedPercent === "number" ? Math.max(0, 100 - d.extraUsedPercent) : 50;
      return { tier: 2, score: 200 + extraRem, available: true };
    }
    let rem =
      typeof d.planUsedPercent === "number"
        ? Math.max(0, 100 - d.planUsedPercent)
        : typeof acc.quotaPercent === "number"
          ? acc.quotaPercent
          : 50;
    if (extraIsCap && typeof d.extraUsedPercent === "number") {
      rem = Math.min(rem, Math.max(0, 100 - d.extraUsedPercent));
    }
    return { tier: q.status === "low" ? 3 : 5, score: rem, available: true };
  }
  if (typeof acc.quotaPercent === "number") {
    return { tier: q.status === "low" ? 3 : 5, score: acc.quotaPercent, available: true };
  }
  if (acc.authState === "authenticated") {
    return { tier: 4, score: 50, available: true };
  }
  return { tier: 2, score: 50, available: true };
}

export function compareAccountAvailability(
  a: AccountRecord,
  b: AccountRecord,
  state?: ManagerSnapshot | null
): number {
  const sa = scoreAccountAvailability(a, state ? findAccountPageError(state, a) : null);
  const sb = scoreAccountAvailability(b, state ? findAccountPageError(state, b) : null);
  if (sb.tier !== sa.tier) return sb.tier - sa.tier;
  return sb.score - sa.score;
}

export function formatShortResetText(raw: string | null): string {
  const clean = (raw ?? "").trim();
  if (!clean) return "";
  const m = clean.match(/^(?:每周限额将在|周限额重置时间[:：]?|将在)\s*(.+?)\s*$/);
  if (m && m[1]) {
    const inner = m[1].trim();
    const zhReset = inner.endsWith("重置") ? inner : t("{0}重置", inner);
    return tBackend(zhReset);
  }
  return tBackend(clean);
}

export function formatShortExtraText(
  detail: QuotaDetail,
  extraDepleted: boolean
): string | null {
  if (
    !detail.extraLabel &&
    !detail.extraValue &&
    typeof detail.extraUsedPercent !== "number"
  ) {
    return null;
  }
  const prefix =
    detail.extraLabel && /月|monthly/i.test(detail.extraLabel)
      ? t("月")
      : detail.extraLabel && /周|weekly/i.test(detail.extraLabel)
        ? t("周")
        : t("额外");
  if (extraDepleted) {
    return t("{0} 100% · 已耗尽", prefix);
  }
  const parsed = splitQuotaValue(detail.extraValue ?? "");
  const pctPart =
    typeof detail.extraUsedPercent === "number"
      ? t("已用 {0}%", detail.extraUsedPercent)
      : tBackend(parsed.main.replace(/^已使用\s*/, "").trim());
  const rawNote = parsed.note
    ? parsed.note
        .replace(/个?口令$/, "")
        .replace(/\s*tokens?$/i, "")
        .trim()
    : "";
  const remMatch = rawNote.match(/^剩余\s*(.+)$/);
  const notePart = remMatch ? t("余 {0}", remMatch[1].trim()) : tBackend(rawNote);
  if (pctPart && notePart) {
    return `${prefix} ${pctPart} · ${notePart}`;
  }
  if (notePart) {
    return `${prefix} · ${notePart}`;
  }
  if (pctPart) {
    return `${prefix} ${pctPart}`;
  }
  return detail.extraLabel ? tBackend(detail.extraLabel) : t("额外额度");
}

export function formatLocalDateTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatCookieExpiry(acc: AccountRecord): CookieExpiryDisplay | null {
  if (acc.authState === "logged_out") return null;

  if (typeof acc.cookieExpiresAtMs === "number") {
    const diffMs = acc.cookieExpiresAtMs - Date.now();
    const absStr = formatLocalDateTime(acc.cookieExpiresAtMs);
    if (diffMs <= 0) {
      return {
        tone: "expired",
        shortText: t("Cookie 已过期"),
        detailText: t("Cookie 已于 {0} 过期（需重新登录或刷新）", absStr),
        tooltip: t("Cookie 过期时间：{0}", absStr),
      };
    }

    const days = Math.floor(diffMs / 86_400_000);
    const hours = Math.floor((diffMs % 86_400_000) / 3_600_000);
    const mins = Math.max(1, Math.floor((diffMs % 3_600_000) / 60_000));

    const shortText =
      days >= 365
        ? t("Cookie 约 {0} 年", (days / 365).toFixed(1).replace(/\.0$/, ""))
        : days >= 1
          ? t("Cookie 剩 {0} 天", days)
          : hours >= 1
            ? t("Cookie 剩 {0} 小时", hours)
            : t("Cookie 剩 {0} 分钟", mins);

    const fullRem =
      days >= 1 && hours > 0
        ? t("{0} 天 {1} 小时", days, hours)
        : days >= 1
          ? t("{0} 天", days)
          : hours >= 1
            ? t("{0} 小时 {1} 分钟", hours, mins)
            : t("{0} 分钟", mins);

    const tone: CookieExpiryTone =
      diffMs <= 24 * 3_600_000
        ? "critical"
        : diffMs <= 7 * 86_400_000
          ? "warn"
          : "normal";

    return {
      tone,
      shortText,
      detailText: t("Cookie 有效期至 {0}（剩余 {1}）", absStr, fullRem),
      tooltip: t("Cookie 有效期至 {0}", absStr),
    };
  }

  if (acc.cookieSessionOnly) {
    return {
      tone: "session",
      shortText: t("仅本次会话有效"),
      detailText: t("会话级 Cookie（关闭应用后可能需重新登录）"),
      tooltip: t("浏览器会话级 Cookie，未设置固定过期时间"),
    };
  }

  return null;
}

export function quotaDetailDisplay(
  detail: QuotaDetail,
  state: ReturnType<typeof resolveQuotaState>
) {
  const used = state.usingExtra ? detail.extraUsedPercent : detail.planUsedPercent;
  return {
    label: tBackend(state.usingExtra ? detail.extraLabel || t("额外额度") : detail.planLabel),
    remainingPct: typeof used === "number" ? Math.max(0, Math.min(100, Math.round(100 - used))) : null,
    secondary: state.usingExtra
      ? t("{0} 100% · 已耗尽", tBackend(detail.planLabel))
      : formatShortExtraText(detail, state.extraDepleted),
  };
}

export function renderQuotaDetailPanel(
  detail: QuotaDetail,
  state: ReturnType<typeof resolveQuotaState>
): string {
  const { status } = state;
  const { label, remainingPct: remPct, secondary: shortExtra } = quotaDetailDisplay(detail, state);
  const shortVal =
    remPct !== null
      ? t("余 {0}%", remPct)
      : tBackend(splitQuotaValue(state.usingExtra ? detail.extraValue || "—" : detail.planValue).main);
  const barTone: QuotaStatus =
    remPct !== null
      ? remPct <= 0
        ? "critical"
        : remPct <= 25
          ? "low"
          : "normal"
      : status;
  const barHtml =
    remPct !== null
      ? `<div class="quota-bar-track ${barTone}"><div class="quota-bar-fill ${barTone} ${remPct > 0 ? "has-fill" : ""}" style="width:${remPct}%"></div></div>`
      : `<div class="quota-compact-spacer"></div>`;

  const rawReset = tBackend(detail.planSubtext ?? "");
  const shortReset = formatShortResetText(detail.planSubtext ?? null);
  const fullExtraTitle = state.usingExtra ? shortExtra || "" : [
    detail.extraLabel ? tBackend(detail.extraLabel) : "",
    detail.extraValue ? tBackend(detail.extraValue) : "",
    detail.extraSubtext ? tBackend(detail.extraSubtext) : "",
  ]
    .filter(Boolean)
    .join(" · ");

  const metaHtml =
    shortReset || shortExtra
      ? `
        <div class="quota-compact-meta">
          <span class="quota-sub-text" title="${escapeHtml(rawReset)}">${escapeHtml(shortReset)}</span>
          ${shortExtra ? `<span class="quota-extra-pill ${status}" title="${escapeHtml(fullExtraTitle)}">${escapeHtml(shortExtra)}</span>` : ""}
        </div>
      `
      : "";

  return `
    <div class="quota-compact-main">
      <span class="quota-plan-label ${barTone}">${escapeHtml(label)}</span>
      ${barHtml}
      <span class="quota-val ${barTone}">${escapeHtml(shortVal)}</span>
    </div>
    ${metaHtml}
  `;
}

export function resolveAccountPresence(
  state: ManagerSnapshot,
  acc: AccountRecord
): {
  state: AccountPresenceState;
  label: string;
  resetText: string;
} {
  const pageError = findAccountPageError(state, acc);
  if (acc.authState === "logged_out" || Boolean(pageError)) {
    return {
      state: "offline",
      label: pageError ? t("异常") : t("需重登"),
      resetText: "",
    };
  }
  const quotaState = resolveQuotaState(acc);
  const resetText = formatShortResetText(acc.quotaDetail?.planSubtext ?? null);
  if (quotaState.status === "critical") {
    return {
      state: "limited",
      label: quotaState.label || t("已限额"),
      resetText,
    };
  }
  if (quotaState.status === "low") {
    return {
      state: "low",
      label: quotaState.label || t("偏低"),
      resetText,
    };
  }
  if (acc.authState === "authenticated") {
    return {
      state: "online",
      label: t("在线可聊"),
      resetText,
    };
  }
  return {
    state: "unknown",
    label: t("待检测"),
    resetText,
  };
}

export type AccountReadinessState = "ready" | "warming" | "error" | "sleeping";

export function resolveAccountReadinessPip(
  state: ManagerSnapshot,
  acc: AccountRecord
): {
  state: AccountReadinessState;
  title: string;
} {
  const pageError = findAccountPageError(state, acc);
  const kr = (state.keepReadyStatuses ?? []).find(
    (s) => s.providerId === acc.providerId && s.uuid === acc.uuid
  );
  if (acc.authState === "logged_out" || Boolean(pageError) || kr?.state === "failed") {
    const title =
      acc.authState === "logged_out"
        ? t("需重新登录")
        : pageError
          ? t("页面异常：{0}", tBackend(pageError))
          : kr?.detail
            ? t("常驻预热失败：{0}", tBackend(kr.detail))
            : t("常驻预热失败");
    return { state: "error", title };
  }
  const switching =
    state.switchingAccount?.providerId === acc.providerId &&
    state.switchingAccount?.uuid === acc.uuid;
  if (switching || kr?.state === "waiting") {
    return {
      state: "warming",
      title: kr?.detail ? t("预热中：{0}", tBackend(kr.detail)) : t("正在预热 / 等待就绪"),
    };
  }
  const isMobile = state.platform === "android" || state.platform === "ios";
  const authed = acc.authState === "authenticated";
  const active =
    authed &&
    !isMobile &&
    state.activeAccount?.providerId === acc.providerId &&
    state.activeAccount?.uuid === acc.uuid;
  const warm =
    authed &&
    (state.warmAccounts ?? []).some(
      (w) => w.providerId === acc.providerId && w.uuid === acc.uuid
    );
  const protocolReady =
    authed &&
    (acc.providerId === "cue" ||
      acc.providerId === "xiaodou" ||
      acc.providerId === "dot" ||
      Boolean(acc.lightweightChat));
  if ((authed && kr?.state === "ready") || warm || active || protocolReady) {
    return {
      state: "ready",
      title: acc.keepReady ? t("常驻已就绪 · 切换免重载") : t("后台已就绪 · 可秒切"),
    };
  }
  return { state: "sleeping", title: "" };
}

export function renderReadinessPip(pip: { state: AccountReadinessState; title: string }): string {
  if (pip.state === "sleeping") return "";
  return `<span class="wx-presence-dot ${pip.state}" title="${escapeHtml(pip.title)}"></span>`;
}

export function renderPresencePip(presence: { state: AccountPresenceState; label: string; resetText: string }): string {
  const title = presence.resetText
    ? `${presence.label} · ${presence.resetText}`
    : presence.label;
  if (presence.state === "limited") {
    return `<span class="wx-presence-dot limited" title="${escapeHtml(title)}">${tHtml("限")}</span>`;
  }
  if (presence.state === "offline") {
    return `<span class="wx-presence-dot offline" title="${escapeHtml(title)}"></span>`;
  }
  if (presence.state === "low") {
    return `<span class="wx-presence-dot low" title="${escapeHtml(title)}"></span>`;
  }
  if (presence.state === "online") {
    return `<span class="wx-presence-dot online" title="${escapeHtml(title)}"></span>`;
  }
  return `<span class="wx-presence-dot unknown" title="${escapeHtml(title)}"></span>`;
}

export function formatCompactSidebarReset(raw: string | null): string {
  const short = formatShortResetText(raw);
  if (!short) return "";
  if (!/(重置|有效|后|天|小时|分|秒|reset|expire|valid|\d)/i.test(short)) {
    return "";
  }
  return short.replace(/^约\s*/, "").trim();
}

export function buildSidebarQuotaSummary(
  acc: AccountRecord,
  presence: { state: AccountPresenceState; label: string; resetText: string },
  quotaState: ReturnType<typeof resolveQuotaState>
): SidebarQuotaSummary | null {
  if (presence.state === "offline") return null;
  const d = acc.quotaDetail;
  const hasAnyQuota = Boolean(
    d || (acc.quotaText && acc.quotaText.trim()) || typeof acc.quotaPercent === "number"
  );
  if (!hasAnyQuota) return null;

  const tone: SidebarQuotaTone =
    presence.state === "limited"
      ? "limited"
      : quotaState.status === "extra"
        ? "extra"
        : quotaState.status === "low" || presence.state === "low"
          ? "low"
          : "normal";

  const resetText = formatCompactSidebarReset(d?.planSubtext ?? null);

  if (tone === "limited") {
    const limitedLabel =
      quotaState.label && quotaState.label !== t("用尽") ? quotaState.label : t("已限额");
    return {
      tone: "limited",
      barPct: 100,
      remainingPct: 0,
      wideText: limitedLabel,
      narrowText: "0%",
      resetText,
      title: [acc.quotaText ? tBackend(acc.quotaText) : limitedLabel, d?.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
    };
  }

  if (d) {
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));
    if (extraIsCap) {
      const primaryUsed =
        typeof d.planUsedPercent === "number"
          ? Math.max(0, Math.min(100, d.planUsedPercent))
          : null;
      const secondaryUsed =
        typeof d.extraUsedPercent === "number"
          ? Math.max(0, Math.min(100, d.extraUsedPercent))
          : null;
      const primaryRem = primaryUsed !== null ? Math.max(0, Math.min(100, Math.round(100 - primaryUsed))) : null;
      const secondaryRem = secondaryUsed !== null ? Math.max(0, Math.min(100, Math.round(100 - secondaryUsed))) : null;
      const remainingPct =
        primaryRem !== null && secondaryRem !== null
          ? Math.min(primaryRem, secondaryRem)
          : (primaryRem ?? secondaryRem);
      const effectiveTone: SidebarQuotaTone =
        remainingPct !== null && remainingPct <= 0
          ? "limited"
          : remainingPct !== null && remainingPct <= 25
            ? "low"
            : tone;
      const primaryKey = /5小时|5h/i.test(d.planLabel) ? "5h 余 {0}%" : "日 余 {0}%";
      const secondaryKey = /周|weekly/i.test(d.extraLabel || "") ? "周 余 {0}%" : "月 余 {0}%";
      const parts: string[] = [];
      if (primaryRem !== null) parts.push(t(primaryKey, primaryRem));
      if (secondaryRem !== null) parts.push(t(secondaryKey, secondaryRem));
      const fallback = tBackend(splitQuotaValue(d.planValue).main || acc.quotaText || "");
      const wideText = parts.length > 0 ? parts.join(" · ") : fallback;
      const narrowText = remainingPct !== null ? `${remainingPct}%` : fallback;
      return {
        tone: effectiveTone,
        barPct: remainingPct,
        remainingPct,
        wideText,
        narrowText,
        resetText,
        title: [acc.quotaText ? tBackend(acc.quotaText) : wideText, d.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
      };
    }

    if (quotaState.usingExtra) {
      const shortExtra = formatShortExtraText(d, quotaState.extraDepleted) || t("用额外");
      const extraUsed =
        typeof d.extraUsedPercent === "number"
          ? Math.max(0, Math.min(100, d.extraUsedPercent))
          : null;
      const extraRem =
        extraUsed !== null ? Math.max(0, Math.min(100, Math.round(100 - extraUsed))) : null;
      return {
        tone,
        barPct: extraRem,
        remainingPct: extraRem,
        wideText: extraRem !== null ? t("额外余 {0}%", extraRem) : shortExtra,
        narrowText: extraRem !== null ? `${extraRem}%` : t("额外"),
        resetText: formatCompactSidebarReset(d.extraSubtext ?? d.planSubtext ?? null),
        title:
          [
            d.extraLabel ? tBackend(d.extraLabel) : "",
            d.extraValue ? tBackend(d.extraValue) : "",
            d.extraSubtext ? tBackend(d.extraSubtext) : "",
          ].filter(Boolean).join(" · ") || shortExtra,
      };
    }

    if (typeof d.planUsedPercent === "number") {
      const usedPct = Math.max(0, Math.min(100, d.planUsedPercent));
      const remainingPct = Math.max(0, Math.min(100, Math.round(100 - usedPct)));
      const effectiveTone: SidebarQuotaTone =
        remainingPct <= 0 ? "limited" : remainingPct <= 25 ? "low" : tone;
      const baseText = t("剩余 {0}%", remainingPct);
      const wideText = baseText;
      return {
        tone: effectiveTone,
        barPct: remainingPct,
        remainingPct,
        wideText,
        narrowText: `${remainingPct}%`,
        resetText,
        title: [acc.quotaText ? tBackend(acc.quotaText) : wideText, d.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
      };
    }

    const parsedMain = tBackend(splitQuotaValue(d.planValue).main || acc.quotaText || "");
    const pct =
      typeof acc.quotaPercent === "number"
        ? Math.max(0, Math.min(100, Math.round(acc.quotaPercent)))
        : /无限|UNLIMITED/i.test(d.planValue)
          ? 100
          : null;
    return {
      tone,
      barPct: pct,
      remainingPct: pct,
      wideText: pct !== null && pct === 100 && /无限|UNLIMITED/i.test(d.planValue) ? "∞" : parsedMain,
      narrowText: pct !== null ? (/无限|UNLIMITED/i.test(d.planValue) ? "∞" : `${pct}%`) : parsedMain,
      resetText,
      title: [acc.quotaText ? tBackend(acc.quotaText) : parsedMain, d.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
    };
  }

  const remPct =
    typeof acc.quotaPercent === "number"
      ? Math.max(0, Math.min(100, Math.round(acc.quotaPercent)))
      : null;
  const effectiveTone: SidebarQuotaTone =
    remPct !== null && remPct <= 0 ? "limited" : remPct !== null && remPct <= 25 ? "low" : tone;
  const text =
    (remPct !== null ? t("剩余 {0}%", remPct) : "") ||
    (acc.quotaText ? tBackend(acc.quotaText.trim()) : "");
  if (!text) return null;
  return {
    tone: effectiveTone,
    barPct: remPct,
    remainingPct: remPct,
    wideText: text,
    narrowText: remPct !== null ? `${remPct}%` : text,
    resetText: "",
    title: text,
  };
}

export function quotaFreshness(stamp: number | null | undefined, now = Date.now()) {
  if (!stamp || !Number.isFinite(stamp) || stamp <= 0 || stamp > now + 5_000) {
    return { stale: true, text: t("缓存额度 · 更新时间未知") };
  }
  const stale = now - stamp >= 15 * 60_000;
  const date = formatLocalDateTime(stamp);
  return { stale, text: stale ? t("缓存额度 · {0} 更新", date) : t("额度更新于 {0}", date) };
}

export function renderQuotaTime(acc: AccountRecord): string {
  if (!acc.quotaDetail && acc.quotaPercent == null) return "";
  const stamp = Number(acc.quotaDetail?.observedAtMs) || 0;
  const { stale, text } = quotaFreshness(stamp);
  return `<div class="wx-quota-time${stale ? " stale" : ""}" data-quota-stamp="${stamp}">${escapeHtml(text)}</div>`;
}

export function refreshQuotaTimes(now = Date.now()): void {
  if (document.hidden) return;
  document.querySelectorAll<HTMLElement>("[data-quota-stamp]:not(.stale)").forEach((el) => {
    const stamp = Number(el.dataset.quotaStamp);
    if (now - stamp < 15 * 60_000 && stamp <= now + 5_000) return;
    const { text } = quotaFreshness(stamp, now);
    el.classList.add("stale");
    if (el.classList.contains("wx-quota-time")) el.textContent = text;
    else el.title = [el.dataset.quotaTitle, text].filter(Boolean).join(" · ");
  });
}

export function renderQuotaOrb(
  acc: AccountRecord,
  summary: SidebarQuotaSummary | null,
  size: "row" | "mini" = "row"
): string {
  if (!summary) return "";
  const pct = summary.remainingPct;
  const raw = (summary.narrowText || summary.wideText || "").trim();
  const isInf = summary.wideText === "∞" || summary.narrowText === "∞" || /无限|UNLIMITED/i.test(raw);
  const tooltip = [summary.title, summary.resetText].filter(Boolean).join(" · ");

  let fillPct = pct !== null ? Math.max(0, Math.min(100, pct)) : 0;
  let isSyncing = false;
  let label = "";

  if (isInf) {
    fillPct = 100;
    label = "∞";
  } else if (pct !== null) {
    label = `${pct}%`;
  } else if (/同步|sync|loading|检测/i.test(raw)) {
    isSyncing = true;
    fillPct = 0;
  } else if (/限额|用尽|耗尽|limit|deplet/i.test(raw)) {
    fillPct = 0;
    label = "0%";
  } else if (/充足|正常|可用|healthy|good/i.test(raw)) {
    fillPct = 88;
    label = "✓";
  } else {
    const token = raw.match(/\b\d+(?:\.\d+)?[kKmM%]?\b/)?.[0];
    if (token && token.length <= 4) {
      fillPct = 65;
      label = token;
    } else {
      fillPct = 0;
      label = "—";
    }
  }

  const C = 94.25;
  const dashArray = isSyncing ? "28 94.25" : String(C);
  const dashOffset = isSyncing ? "0" : (C * (1 - fillPct / 100)).toFixed(2);

  const stamp = Number(acc.quotaDetail?.observedAtMs) || 0;
  const freshness = !isSyncing && (acc.quotaDetail || acc.quotaPercent != null) ? quotaFreshness(stamp) : null;
  const timeAttrs = freshness ? `data-quota-stamp="${stamp}" data-quota-title="${escapeHtml(tooltip)}"` : "";
  const title = [tooltip, freshness?.text].filter(Boolean).join(" · ");
  return `
    <span class="wx-quota-orb ${size} ${summary.tone}${isSyncing ? " syncing" : ""}${freshness?.stale ? " stale" : ""}" data-quota-hover-provider="${escapeHtml(acc.providerId)}" data-quota-hover-uuid="${escapeHtml(acc.uuid)}" ${timeAttrs} title="${escapeHtml(title)}">
      <svg class="wx-quota-ring-svg" viewBox="0 0 36 36" aria-hidden="true">
        <circle class="wx-ring-track" cx="18" cy="18" r="15" />
        <circle class="wx-ring-arc" cx="18" cy="18" r="15" stroke-dasharray="${dashArray}" stroke-dashoffset="${dashOffset}" />
      </svg>
      ${size === "row" && !isSyncing ? `<span class="wx-quota-ring-val">${escapeHtml(label)}</span>` : ""}
    </span>
  `;
}

export function renderMobileQuotaCaption(
  summary: SidebarQuotaSummary | null,
  hasPreview: boolean,
  lightweight: boolean
): string {
  if (!summary) return hasPreview ? "" : lightweight ? tHtml("点击开始对话") : tHtml("网页隔离会话");
  const { remainingPct, wideText, resetText, tone } = summary;
  // 单一百分比已经在右侧圆环展示。保留双限额、额外用量和重置时间。
  const simple = remainingPct !== null && wideText === t("剩余 {0}%", remainingPct);
  const label = simple && (hasPreview || resetText) ? "" : wideText;
  if (!label && !resetText) return "";
  return `<span class="wx-quota-strip ${tone}">
    ${label ? `<span class="wx-quota-text">${escapeHtml(label)}</span>` : ""}
    ${resetText ? `<span class="wx-quota-reset">${escapeHtml(resetText)}</span>` : ""}
  </span>`;
}

export function findBestAvailableAccount(
  state: ManagerSnapshot,
  providerId: string,
  excludeUuid?: string
): AccountRecord | null {
  let best: AccountRecord | null = null;
  let bestRank: ReturnType<typeof scoreAccountAvailability> | undefined;
  for (const acc of state.accounts) {
    if (acc.providerId !== providerId || acc.uuid === excludeUuid || acc.authState !== "authenticated") continue;
    const rank = scoreAccountAvailability(acc, findAccountPageError(state, acc));
    if (!rank.available) continue;
    if (!bestRank || rank.tier > bestRank.tier || (rank.tier === bestRank.tier && rank.score > bestRank.score)) {
      best = acc;
      bestRank = rank;
    }
  }
  return best;
}
