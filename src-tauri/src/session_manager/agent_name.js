// Shared by the desktop identity probe and the native Android/iOS session scripts.
// Keep this a single expression so it can be embedded without eval or a network request.
(function readAgentName(host, hasChatComposer, composerCenterX, { isElVisible, apiName = window.__maamAgentName, watchChanges = false }) {
  const isMuse = host === 'muse.ai' || host.endsWith('.muse.ai');
  if (isMuse && window.top && window !== window.top) return '';
  const watchLabels = isMuse && watchChanges;
  const getStyle = typeof getComputedStyle === 'function' ? getComputedStyle : window.getComputedStyle;
  const isStyleVisible = el => {
    if (!el || el.isConnected === false) return false;
    for (let cur = el, d = 0; cur && d < 8; cur = cur.parentElement, d++) {
      if (cur.hidden || cur.getAttribute?.('aria-hidden') === 'true') return false;
      if (getStyle) {
        try {
          const st = getStyle(cur);
          if (st && (st.display === 'none' || st.visibility === 'hidden' || st.visibility === 'collapse' || parseFloat(st.opacity) < 0.05)) return false;
        } catch (_) {}
      }
    }
    return true;
  };
  isElVisible ??= el => {
    if (!el || !el.isConnected || !isStyleVisible(el)) return false;
    const r = el.getBoundingClientRect?.();
    return Boolean(r && r.width > 1 && r.height > 1);
  };
  const status = /^(?:[·•]\s*)?(?:正在(?:预热|连接|重连|启动|初始化|唤醒|思考|工作)|空闲中?|待命|在线|已连接|已断开|工作中|思考中|已休眠|休眠中?|忙碌|预热中|连接中|重连中|初始化中|启动中|唤醒中|idle|ready|online|connected|working|thinking|sleeping|busy|warming\s*up|initializing|preparing|connecting|reconnecting|waking(?: up)?|starting up|standby|active)[.…]*$/i;
  const joinedSuffix = /(?:[·•]\s*)?(?:空闲中|已连接|已断开|预热中|连接中|重连中|休眠中|已休眠|工作中|思考中|初始化中|启动中|唤醒中)[.…]*$/;
  // Only split a status from an avatar label. Discard composite API/title values.
  const splitStatus = text => {
    const value = text.replace(/\s+/g, ' ').trim();
    if (!isMuse) return value;
    if (status.test(value.replace(/^Muse\s*(?:is\s+)?/i, ''))) return '';
    const progress = value.lastIndexOf('正在');
    if (progress > 0 && status.test(value.slice(progress))) return value.slice(0, progress).replace(/[ ·•]+$/, '');
    for (const sep of value.matchAll(/(?:\s*[·•]\s*|\s+(?:is\s+)?)/gi)) {
      if (status.test(value.slice(sep.index + sep[0].length))) return value.slice(0, sep.index);
    }
    const suffix = joinedSuffix.exec(value);
    if (suffix && suffix.index > 0) {
      const prefix = value.slice(0, suffix.index).replace(/[ ·•]+$/, '');
      if (prefix) return prefix;
    }
    return value;
  };
  const badRe = /^(?:Meta|Muse|Hatch|Hark|Cue|Dot|Button|Settings|Profile|Account|Account Details|Details|User|Avatar|Loading|Unknown|Home|Chat|New Chat|Log in|Sign up|Logout|Sign out|Connected|Online|Offline|Active|Default|General|Today|Tasks|Billing|Usage|Subscription|Plan|Plans|Free|Pro|Plus|Integrations|Connections|Extensions|Browser|Sidebar|Menu|Notifications|Security|Privacy|Language|Theme|Google|Chrome|Gmail|Calendar|GitHub|Notion|Slack|Muse for Chrome|Download Muse for Chrome|warming(?:\s+up)?|waking(?:\s+up)?|awakening|starting(?:\s+up)?|initializing|booting|connecting|reconnecting|disconnecting|disconnected|thinking|working|searching|researching|typing|replying|responding|generating|processing|preparing|sending|syncing|refreshing|waiting|running|executing|analyzing|reading|idle|busy|sleeping|asleep|ready|unavailable|error|failed|retry|retrying|待登录账号|已登录账号|通用|设置|已连接|未连接|已断开|断开连接|在线|离线|已离线|连接中|已休眠|休眠|空闲|待命|忙碌|未就绪|已就绪|已阅读|发送失败|连接失败|连接超时|网络异常|预热|启动|重连|聊天|今天|昨天|明天|预定任务|查看所有.*|账号|账户|账号详情|账户详情|详情|详细信息|个人资料|我的账号|使用情况|用量|额度|账单|订阅|套餐|免费版|专业版|高级版|升级|扩展|扩展程序|插件|浏览器|集成|连接的应用|已关联|未关联|退出|退出登录|登录|重新登录|新建|历史|帮助|关于)$/i;
  const taskPhraseRe = /(?:预定任务|智能体功能导览|查看所有|任务导览|^每天|^每周|^每月|^定时|^提醒|^任务\s*\d|账号详情|账户详情|详细信息|个人资料|使用情况|连接的应用|muse for chrome|^(?:正在|努力|仍在|即将|准备|开始|重新)|^(?:预热|连接|重连|启动|初始化|唤醒|加载|思考|工作|搜索|检索|回复|输入|生成|处理|准备|发送|待命|空闲|休眠|同步|刷新|等待|执行|运行|分析|读取|解析|查询)中$)/i;
  const isValidAgent = (raw) => {
    if (typeof raw !== 'string') return '';
    const clean = raw.replace(/\s+/g, ' ').trim();
    if (!clean || clean.length > 20) return '';
    if (isMuse && (splitStatus(clean) !== clean || /^(?:动态|feed|文档|documents)$/i.test(clean)
        || /·\s*[(（]\s*\d+\+?\s*[)）]\s*(?:聊天|chats?)$/i.test(clean))) return '';
    if (/^(?:[(（]\s*\d+\+?\s*[)）]\s*)?(?:聊天|chats?)(?:\s*[(（]\s*\d+\+?\s*[)）])?$/i.test(clean)) return '';
    if (/^(?:通话|邀请|批准记录|发礼物|送礼物|语音通话|视频通话|更换头像|编辑头像|查看资料|call|invite|approval (?:history|log|records)|send (?:a )?gift|voice call|video call|edit avatar|view profile)$/i.test(clean)) return '';
    if (clean.includes('@') || /^https?:\/\//i.test(clean) || /^\d+$/.test(clean) || badRe.test(clean) || taskPhraseRe.test(clean)) return '';
    if (/[，。！？：；、,.!?:;\n\r]/.test(clean)) return '';
    if (/^\d+\s*项/.test(clean) || /^EP\d+/i.test(clean) || /^\d{1,2}:\d{2}$/.test(clean)) return '';
    return clean;
  };
  const apiCand = isValidAgent(apiName || '');
  // Keep a DOM result separate from the API. Treating it as an API name
  // would make the next probe skip the very same unmarked avatar.
  const header = window.__maamAgentHeader;
  const lastName = header && (header.api === apiCand || header.name === apiCand || (isMuse && apiName && !apiCand))
    ? isValidAgent(header.name) : '';
  if (header && !lastName) delete window.__maamAgentHeader;
  // A foreground desktop check compares only these short labels. Do not walk
  // the document or force layout while a chat is idle or streaming a reply.
  const labels = [];
  let expectedHeader = window.__maamAgentHeader;
  const labelText = (node, aria) => splitStatus(((aria ? node.getAttribute?.('aria-label') : node.data ?? node.textContent) || '').slice(0, 61));
  const watch = (node, aria = false) => {
    if (watchLabels && labels.length < 4 && !labels.some(item => item.node === node && item.aria === aria)) {
      labels.push({node, aria, before: labelText(node, aria)});
    }
  };
  const unconfirmedApi = lastName ? '' : apiCand;
  const anchors = '[data-hatch-avatar-host], [data-hatch-media-owner="avatar-layer"], [data-hatch-avatar-media-static], [class*="hatch-avatar" i], [data-avatar-parity-side] img';
  const hadAnchor = Boolean(document.querySelector?.(anchors));
  if (!isMuse && (lastName || apiCand || !hadAnchor)) return lastName || apiCand;
  const activeDialog = () => Array.from(document.querySelectorAll('dialog[open], [role="dialog"][aria-modal="true"], [data-state="open"][role="dialog"]')).filter(isElVisible).pop();
  const pathBefore = location.pathname;
  const dialog = activeDialog();
  const hadDialog = Boolean(dialog);
  if (watchLabels) {
    window.__maamMuseNameChanged = () => {
      if (window.__maamAgentName !== apiName || window.__maamAgentHeader !== expectedHeader) return true;
      if (location.pathname !== pathBefore) return true;
      if (hadDialog && !activeDialog()) return true;
      if (!labels.length && (Boolean(document.querySelector?.(anchors)) !== hadAnchor || Boolean(activeDialog()) !== hadDialog)) return true;
      for (const {node, aria, before} of labels) {
        if (node.isConnected === false || labelText(node, aria) !== before) return true;
      }
      return false;
    };
  }
  const blockedPage = /\/(login|signin|signup|auth|settings|account|billing|usage|plans?|subscription|integrations?|connections?|extensions?|help|about|privacy|terms|details?)\b/i;
  if (blockedPage.test(location.pathname)) return '';
  const profilePage = /\/profile\b/i.test(location.pathname);
  const viewCenterX = (window.innerWidth || 0) / 2;
  const chatCenterX = composerCenterX > 0 ? composerCenterX : viewCenterX;
  const nearChatCenter = (cx, maxFrac = 0.24, minPx = 120) => {
    if (!window.innerWidth) return true;
    const tol = Math.max(minPx, window.innerWidth * maxFrac);
    return Math.abs(cx - chatCenterX) <= tol || Math.abs(cx - viewCenterX) <= tol;
  };

  const ignore = 'article, figure, [role="log"], [data-message-id], [data-message-author-role], [data-role="user"], [data-role="assistant"], [class*="message-bubble" i], [data-testid*="message" i], [data-testid*="task" i], [hidden], [data-hatch-avatar-host-hidden="true"]';
  const visibleRect = (el, allowNav = false) => {
    if (!el || el.closest?.(ignore) || (!allowNav && el.closest?.('nav')) || !isStyleVisible(el)) return null;
    const r = el.getBoundingClientRect?.();
    if (!r || !r.width || !r.height || r.bottom <= 0 || (window.innerHeight && r.top >= window.innerHeight)) return null;
    if (window.innerWidth && (r.right <= 0 || r.left >= window.innerWidth)) return null;
    return r;
  };
  const readName = el => {
    if (el.closest?.('a, [aria-hidden="true"], [role="dialog"]')) return '';
    for (let p = el.parentElement, d = 0; p && p !== document.body && d < 4; p = p.parentElement, d++) {
      if ((p.childElementCount || 0) > 16 || p.clientHeight > 280) break;
      const text = (p.innerText || '').trim();
      if (text.length > 300) break;
      if (/预定任务|\bScheduled\b|\bTasks\b/i.test(text) && !/已连接|\bConnected\b/i.test(text)) return '';
    }
    const text = el.innerText || el.textContent || '';
    if (text.length > 60) return '';
    watch(el);
    return isValidAgent(splitStatus(text));
  };
  const remember = (name, unmarked = false) => {
    window.__maamAgentHeader = { name, api: apiCand, unmarked };
    expectedHeader = window.__maamAgentHeader;
    return name;
  };
  // The name can be a bare text node in the avatar button, or a separate
  // non-interactive overlay. Hit-testing misses both. Measure only short
  // labels in the avatar's own compact group, never the conversation.
  const stackedName = (avatar, r, profile, modal) => {
    if (!document.createTreeWalker || !document.createRange) return '';
    const x = r.left + r.width / 2;
    let box = avatar;
    for (let i = 0; i < 6; i++) {
      const p = box.parentElement;
      if (!p || p === document.body || p === document.documentElement || p.childElementCount > 16) break;
      const bounds = p.getBoundingClientRect();
      if (bounds.height > (profile ? 480 : 200)) break;
      box = p;
      if (p === modal || p.matches('header, nav, [role="banner"]')) break;
    }
    const range = document.createRange();
    const groups = [box, box.nextElementSibling, box.nextElementSibling?.nextElementSibling];
    const tolerance = profile ? Math.min(72, Math.max(36, r.width * .45)) : Math.min(44, Math.max(24, r.width * .48));
    let name = '', nameY = Infinity, statusY = Infinity, joinedStatus = false;
    for (const group of groups) {
      if (!group || (modal && !modal.contains(group)) || group.closest(ignore)) continue;
      const bounds = group.getBoundingClientRect();
      if (bounds.height > (profile ? 480 : 200)) continue;
      if (group !== box && (bounds.top > r.bottom + 96 || bounds.bottom < r.bottom - 18)) continue;
      const walker = document.createTreeWalker(group, 4 /* SHOW_TEXT */);
      for (let i = 0, t; i < 48 && (t = walker.nextNode()); i++) {
        if (t.length > 60 || !t.data.trim()) continue;
        let el = t.parentElement;
        if (!el || el.closest('a, form, svg, [contenteditable], [aria-hidden="true"], [role="menu"]') || !visibleRect(el, true)) continue;
        range.selectNodeContents(t);
        let line = range.getBoundingClientRect();
        let text = t.data.trim(), labelNode = t;
        // Adjacent inline spans (including emoji) form one name.
        while (el && el !== group && !el.contains(avatar)) {
          const b = el.getBoundingClientRect();
          if (!b.height || b.height > line.height + 20 || b.width > 320 || b.width > line.width + 64) break;
          if (el.querySelector?.('button, [role="button"]')) break;
          const kidCount = el.children ? el.children.length : (el.childElementCount || 0);
          if (kidCount > 1) {
            const kids = el.children ? Array.from(el.children) : [];
            const mergesSibling = kids.length === 0 || kids.some(k => {
              if (k.getAttribute?.('role') === 'button') return true;
              const kt = (k.textContent || '').trim();
              if (kt && status.test(kt)) return true;
              const tag = k.tagName?.toUpperCase();
              return Boolean(tag && !/^(?:SPAN|B|STRONG|EM|I|SMALL)$/.test(tag));
            });
            if (mergesSibling) break;
          }
          const joined = (el.innerText || '').trim();
          if (!joined || joined.length > 60 || joined.includes('\n')) break;
          text = joined;
          labelNode = el;
          line = b;
          el = el.parentElement;
        }
        const dy = line.top + line.height / 2 - r.bottom;
        if (line.width < 2 || line.width > 320 || line.height < 9 || line.height > 54 ||
            Math.abs(line.left + line.width / 2 - x) > tolerance ||
            dy < -16 || dy > (profile ? 96 : 42)) continue;
        if (status.test(text)) {
          statusY = Math.min(statusY, dy);
          if (!name) watch(labelNode);
        }
        else if (dy < nameY && dy <= (profile ? 56 : 42)) {
          watch(labelNode);
          const label = splitStatus(text);
          const candidate = isValidAgent(label);
          if (candidate) {
            name = candidate;
            nameY = dy;
            joinedStatus = label !== text.replace(/\s+/g, ' ').trim();
          }
        }
      }
    }
    // A profile needs the status line too. An arbitrary dialog heading or
    // the account owner's display name must never become a Muse nickname.
    if (profile && !joinedStatus && !(nameY < statusY && statusY - nameY <= 60)) return '';
    return name;
  };
  const topBar = 'header, nav, [role="banner"]';
  const readPortrait = (modal, profileOnly) => {
    const scope = modal || document;
    const media = modal || profileOnly ? 'img, video, canvas' :
      ':is(aside, [role="complementary"], ' + topBar + ') :is(img, video, canvas)';
    const portraits = scope.querySelectorAll?.(anchors + ', ' + media) || [];
    let anchorBadge = '', badge = '';
    const seen = new Set();
    for (const avatar of portraits) {
      const r = visibleRect(avatar, true);
      if (!r || r.width < 28 || r.width > 280 || Math.abs(r.width - r.height) > r.width * 0.25) continue;
      const isAnchor = Boolean(avatar.matches?.(anchors) || avatar.closest?.(anchors));
      const forcedProfile =
        r.width >= 88 ||
        Boolean(modal) ||
        profileOnly ||
        Boolean(avatar.closest?.('aside, [role="complementary"]'));
      if (!forcedProfile) {
        if (r.width >= 72) {
          const verifiedCard = stackedName(avatar, r, true, modal);
          if (verifiedCard) return verifiedCard;
        }
        if (r.top < -8 || r.top > 100) continue;
        if (!isAnchor && !avatar.closest?.(topBar)) continue;
      }
      const key = [r.left, r.top, r.width, r.height].join(',');
      if (seen.has(key)) continue;
      seen.add(key);
      const name = stackedName(avatar, r, forcedProfile, modal);
      if (forcedProfile && name) return name;
      if (name) {
        if (isAnchor && !anchorBadge) anchorBadge = name;
        else if (!badge) badge = name;
      }
    }
    return anchorBadge || badge;
  };
  if (isMuse) {
    // A short profile visit can fall entirely between two identity probes.
    // Sample the card once on opening, without polling the page in the background.
    if (!window.__maamPortraitHook && document.addEventListener && !dialog && !profilePage) {
      window.__maamPortraitHook = true;
      let timer, retryTimer;
      document.addEventListener('click', e => {
        const target = e.target;
        const control = target?.closest?.('button, [role="button"]');
        if (!target?.closest?.(anchors) && !control?.querySelector(anchors + ', img, video, canvas')) {
          const known = window.__maamAgentHeader?.name;
          if (!known || !control || control.closest(ignore) || control.textContent?.trim() !== known) return;
        }
        const rect = visibleRect(control || target, true);
        if (!rect || rect.top > 120 || rect.height > 140) return;
        clearTimeout(timer);
        clearTimeout(retryTimer);
        timer = setTimeout(() => {
          if (blockedPage.test(location.pathname) || window.__maamAuthCheck?.status === 'invalid') return;
          const name = readPortrait(activeDialog(), true);
          if (name) {
            window.__maamAgentHeader = { name, api: isValidAgent(window.__maamAgentName || '') };
          } else {
            retryTimer = setTimeout(() => {
              if (blockedPage.test(location.pathname) || window.__maamAuthCheck?.status === 'invalid') return;
              const delayed = readPortrait(activeDialog(), true);
              if (delayed) window.__maamAgentHeader = { name: delayed, api: isValidAgent(window.__maamAgentName || '') };
            }, 550);
          }
        }, 400);
      }, true);
    }
    const name = readPortrait(dialog, profilePage);
    if (name) return remember(name);
  }
  if (dialog || profilePage) return '';
  const names = '[data-testid*="hatch-name" i], [data-testid*="companion-name" i], [data-testid*="agent-name" i], [data-testid*="muse-name" i], [class*="hatch-name" i], [class*="companion-name" i]';
  for (const el of document.querySelectorAll(names)) {
    const name = visibleRect(el, true) && readName(el);
    if (name) return remember(name);
  }

  // The Windows header can span the whole window. Bound the name relative
  // to its avatar, not the header width or the conversation's document title.
  const besideAvatar = (avatar, r, generic) => {
    const chipSel = 'button, [role="button"]';
    const button = avatar.closest?.(chipSel);
    let best = '', bestScore = -Infinity;
    const seen = new Set();
    let box = avatar.parentElement;
    for (let depth = 0; box && box !== document.body && depth < 4; depth++, box = box.parentElement) {
      const rect = box.getBoundingClientRect();
      if (rect.height > (generic ? 160 : 240)) break;
      for (const node of box.querySelectorAll('h1, h2, h3, h4, p, span, div, strong, b')) {
        if (seen.has(node)) continue;
        seen.add(node);
        if (node === avatar || node.contains(avatar) || avatar.contains(node)) continue;
        const heading = /^H[1-4]$/.test(node.tagName);
        if (!heading && node.children?.length &&
            !(isMuse && node.children.length === 1 && node.children[0].tagName?.toLowerCase() === 'svg')) continue;
        const nodeButton = node.closest?.(chipSel);
        const sr = visibleRect(node, true);
        if (!sr || sr.height > 44 || sr.width > 360) continue;
        const dx = Math.abs(sr.left + sr.width / 2 - r.left - r.width / 2);
        const inline = Boolean(button && nodeButton === button && Math.abs(sr.top + sr.height / 2 - r.top - r.height / 2) <= 24);
        const rightBeside = rect.height <= 160 && sr.left >= r.right - 10 && sr.left - r.right <= 64 &&
          Math.abs((sr.top + sr.height / 2) - (r.top + r.height / 2)) <= Math.max(24, r.height * 0.65);
        if (nodeButton && nodeButton !== button && !(rightBeside && !(button?.textContent || '').trim())) continue;
        if (!rightBeside && (inline ? dx > 180 : (dx > Math.max(56, sr.width / 2) || sr.top < r.top + r.height * 0.4 || sr.top > r.bottom + 56))) continue;
        const name = readName(node);
        if (!name) continue;
        const style = getStyle?.(node);
        const gap = rightBeside ? Math.max(0, sr.left - r.right) : dx;
        const score = (heading ? 300 : 0) + (parseFloat(style?.fontSize) || 0) * 10
          + (parseInt(style?.fontWeight, 10) >= 600 ? 60 : 0) - gap - Math.max(0, sr.top - r.bottom);
        if (score > bestScore) { bestScore = score; best = name; }
      }
    }
    return best;
  };
  const avatarLabel = el => {
    if (el) watch(el, true);
    const label = isValidAgent(el?.getAttribute?.('aria-label') || '');
    if (/^(?:(?:编辑|更换|修改|查看|上传|设置|打开)(?:头像|形象|资料|昵称)|(?:edit|change|view|upload|set|open) (?:avatar|profile|photo|nickname))$/i.test(label)) return '';
    return label;
  };
  // On Muse the floating name can be a sibling overlay outside the avatar's
  // container. Only inspect the small strip immediately below a top avatar.
  const floatingName = (r, generic, inTopBar = false) => {
    if (!isMuse || !document.elementsFromPoint || r.top < -8 || r.top > 100 ||
        r.width < 28 || r.width > 120 || r.height < 28 || r.height > 120) return '';
    const x = r.left + r.width / 2;
    if (generic && !inTopBar && !nearChatCenter(x, 0.2, 110)) return '';
    const offsets = r.height < 40 ? [2, 10, 22] : [-4, 2, 10, 22];
    for (const offset of offsets) {
      for (const node of document.elementsFromPoint(x, r.bottom + offset).slice(0, 5)) {
        if (!/^(?:BUTTON|H[1-4]|SPAN|DIV|P|STRONG|B)$/.test(node.tagName)) continue;
        const sr = visibleRect(node, true);
        if (!sr || sr.height < 11 || sr.height > 44 || sr.width > 260 ||
            sr.top < r.bottom - 18 || sr.top > r.bottom + 28 ||
            Math.abs(sr.left + sr.width / 2 - x) > 22) continue;
        if (generic && !node.closest?.('button, [role="button"]') && !node.closest?.(topBar)) continue;
        if (node.querySelector?.('input, textarea, [contenteditable="true"], img, video')) continue;
        const name = readName(node);
        if (name) return name;
      }
    }
    return '';
  };
  let aria = '', buttonLabel = '';
  for (const anchor of document.querySelectorAll(anchors)) {
    const r = visibleRect(anchor, true);
    if (!r) continue;
    const name = besideAvatar(anchor, r, false) || floatingName(r, false);
    if (name) return remember(name);
    const button = anchor.closest?.('button, [role="button"]');
    if (anchor !== button) aria ||= avatarLabel(anchor);
    // A wrapping button may describe an action while the name is unmounted.
    buttonLabel ||= avatarLabel(button);
  }
  if (isMuse) {
    // Only follow an unmarked avatar once it supplied or confirmed the name.
    // A caption must not displace an explicit header while it is unmounted.
    const preferred = unconfirmedApi || aria || (header?.unmarked ? '' : lastName);
    for (const media of document.querySelectorAll('img, video, canvas')) {
      const inTopBar = Boolean(media.closest?.(topBar));
      const r = visibleRect(media, inTopBar);
      if (!r) continue;
      // In split view a plain div can replace both the dialog and top badge.
      if (r.top >= 0 && r.top <= 320 && r.width >= 72 && r.width <= 280 &&
          Math.abs(r.height - r.width) <= r.width * 0.25 && r.left + r.width / 2 >= viewCenterX * 0.85) {
        const profile = stackedName(media, r, true);
        if (profile) return remember(profile);
      }
      if (r.top > 120 || r.width < 28 || r.width > 120 || r.height < 28 || r.height > 120) continue;
      if (!inTopBar && !nearChatCenter(r.left + r.width / 2, 0.24, 140)) continue;
      if (media.closest?.('button, [role="button"]')) {
        const badge = stackedName(media, r, false);
        if (badge) return remember(badge, !inTopBar);
      }
      const floating = floatingName(r, true, inTopBar);
      if (floating) return remember(floating, !inTopBar);
      const name = besideAvatar(media, r, true);
      if (!name) continue;
      const marked = Boolean(inTopBar || media.closest?.('[class*="avatar" i], [data-testid*="avatar" i]'));
      if (!marked && preferred && name !== preferred) continue;
      return remember(name, !marked);
    }
  }
  if (aria && (!unconfirmedApi || aria === apiCand)) return remember(aria);
  // Only the exact Muse chat title identifies a companion. A free-form
  // task title, unread counter or a stale title must not replace a live name.
  if (isMuse && hasChatComposer && !lastName && !apiCand) {
    const title = /^(?:[(（]\d+\+?[)）]\s*)?(?:聊天|chats?)(?:\s*[—–]\s*|\s+[|·-]\s+)([^—–|·\r\n]+?)(?:\s+[—–-]\s+Muse)?$/i.exec((document.title || '').trim());
    const name = title && isValidAgent(title[1]);
    if (name) return name;
  }
  if (isMuse && !lastName && apiCand) return remember(apiCand);
  return lastName || apiCand || buttonLabel;
})
