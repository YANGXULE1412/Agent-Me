import type { CardSession } from "./model";
import { compactReader } from "./reader";

interface Message {
  id?: string;
  role: "user" | "assistant" | "unknown";
  content: string;
  createdAtMs?: number;
  status?: string;
  attachments?: string[];
}

export interface History {
  uuid: string;
  topic: string | null;
  topicId?: string | null;
  source: "direct" | "web" | "unloaded" | "offline";
  revision?: string | null;
  allowChoices?: boolean;
  messages: Message[];
  truncated: boolean;
}

export interface CardService {
  read(uuid: string, latestOnly: boolean): Promise<History>;
  prewarm(uuid: string): Promise<void>;
  reply(request: {uuid: string; source: string; revision: string; text: string}): Promise<void>;
  listen(ticket: string, english: boolean): Promise<string>;
  cancel(ticket: string): Promise<void>;
}

type Translate = (zh: string, en: string) => string;
type Tag = keyof HTMLElementTagNameMap;
const modeKey = "agentme.muse-card.send-mode";

function element<K extends Tag>(tag: K, cls: string, text = "") {
  const node = document.createElement(tag);
  node.className = cls;
  node.textContent = text;
  return node;
}

// Offer the last explicit A/B or numbered question only. Never infer an
// action from a list of steps, a code sample, a tool call or an approval prompt.
export function question(text: string) {
  // Match the web reader's full-message limit. Check the *entire* message even
  // when the closing question is several screens below the introduction.
  if (text.length > 16_000 || /\x60{3}|~~~|https?:\/\/|授权|审批|权限|密[码钥]|验证码|删除|付款|支付|执行命令|批准|permission|approve|password|authorize|delete|checkout/i.test(text)) return;
  const lines = text.trim().split(/\r?\n/);
  const answers: {key:string; text:string}[] = [];
  while (lines.length > 1) {
    const line = lines.at(-1)!.trim();
    if (!line) { lines.pop(); continue; }
    const row = /^(?:[-*]\s+)?(?:\*\*)?([A-F1-6])(?:\*\*)?([.、。:：)）．])(.*)$/i.exec(line);
    if (!row) break;
    // A measurement or time such as 1.5 m or 2:30 is not a numbered response.
    if (/\d/.test(row[1]) && /[.．:：]/.test(row[2]) && /^[0-9０-９]/.test(row[3])) return;
    const label = row[3].replace(/\*\*/g,"").trim();
    // Reject the whole group rather than sending a shortened or partial answer.
    if (!label || answers.length === 6 || Array.from(label).length > 120 || /[<>\u0000-\u001f]/.test(label)) return;
    answers.unshift({key: row[1].toUpperCase(), text: label});
    lines.pop();
  }
  const keys = answers.map(a => a.key).join("");
  if (keys.length < 2 || !("ABCDEF".startsWith(keys) || "123456".startsWith(keys))) return;
  if (new Set(answers.map(a => a.text)).size !== answers.length) return;
  if (!/(?:哪|你选|请选择|请选|请回复|想要|二选一|三选一|选一个|[?？]\**$|\b(?:choose|pick|select|which|prefer)\b)/i.test(lines.at(-1)!.trim())) return;
  return { prompt: lines.join("\n").trimEnd(), answers };
}

// A change in send permission (for example, a draft or the end of streaming)
// is not necessarily a new message. Reading and sending use different checks.
function sameTurn(prev: History | undefined, next: History) {
  if (!prev || prev.uuid !== next.uuid || prev.source !== next.source ||
      prev.topicId !== next.topicId || (!next.topicId && prev.topic !== next.topic)) return false;
  const a = prev.messages.at(-1), b = next.messages.at(-1);
  if (!a || !b || a.role !== b.role) return false;
  if (a.id || b.id) return a.id === b.id;
  const extending = a.status === "streaming" || (prev.source === "web" && !prev.revision);
  return a.createdAtMs === b.createdAtMs && (a.content === b.content || (extending && b.content.startsWith(a.content)));
}

function textFor(message: Message, say: Translate) {
  const attachments = (message.attachments ?? []).map(kind =>
    kind === "image" ? say("[图片]", "[Image]") : kind === "audio" ? say("[语音]", "[Audio]") : say("[附件]", "[Attachment]"));
  return [message.content.trim(), ...attachments].filter(Boolean).join("\n");
}

function choiceText(text: string) {
  const label = element("span", "choice-text", text);
  // Prefer a natural pause when a Chinese label wraps. Either half can still
  // wrap on its own, and the source text used for the reply remains intact.
  const parts = /^(.{4,16}[，；。])(.{4,17})$/u.exec(text);
  if (parts) label.replaceChildren(element("span", "", parts[1]), element("span", "", parts[2]));
  return label;
}

function stamp(time: number, english: boolean) {
  const date = new Date(time);
  if (!Number.isFinite(date.valueOf())) return "";
  const today = new Date().toDateString() === date.toDateString();
  return date.toLocaleString(english ? "en-GB" : "zh-CN", {
    ...(today ? {} : {month: "numeric", day: "numeric"}), hour: "2-digit", minute: "2-digit", hour12: false,
  });
}

export function conversation(
  root: HTMLElement, api: CardService, say: Translate, feedback: (text: string) => void,
  portrait: (face: HTMLElement, session: CardSession) => void,
) {
  const get = <T extends HTMLElement = HTMLElement>(selector: string) => root.querySelector<T>(selector)!;
  const feed = get(".feed"), title = get(".subject"), hint = get(".voice-hint");
  const mic = get<HTMLButtonElement>(".mic"), refresh = get<HTMLButtonElement>(".refresh");
  const jump = get<HTMLButtonElement>(".jump");
  const mode = get(".send-mode"), review = get(".review"), reviewBody = get(".review-body");
  const instant = get<HTMLButtonElement>(".instant"), confirm = get<HTMLButtonElement>(".confirm");
  const discard = get<HTMLButtonElement>(".discard"), send = get<HTMLButtonElement>(".send");
  const reader = compactReader(root, feed, say);
  let selected: CardSession | undefined;
  let state: History | undefined;
  let english = false, latest = 0, loading = false, again = false, failed = false;
  let requestedAgain = false;
  let recorder: string | null = null;
  let listening = false;
  // Only the preference is persistent. Never store a transcript or transfer
  // an unconfirmed reply to a different selection or revision.
  let reviewFirst = false;
  try { reviewFirst = localStorage.getItem(modeKey) === "confirm"; } catch { /* private WebView */ }
  let pending: { data: History; text: string } | undefined;
  let poll: number | undefined, debounce: number | undefined;
  let lastWebUpdate = -Infinity;
  let wakeTimer: number | undefined;
  let wakeUntil = 0; // 0 = no attempt for this selection, -1 = already tried.
  let selection = 0;
  let atBottom = false;
  const sending = new Set<string>();
  const dispatched = new Map<string, {revision: string; status: "submitted" | "uncertain" | "draft"}>();

  function canReply(data?: History) {
    return !!data?.revision && data.uuid === selected?.uuid && !sending.has(data.uuid)
      && dispatched.get(data.uuid)?.revision !== data.revision && !failed;
  }
  function setMode(value: boolean) {
    if (mode.hidden || reviewFirst === value || pending || recorder) return;
    reviewFirst = value;
    try { localStorage.setItem(modeKey, value ? "confirm" : "instant"); } catch { /* keep it for this window */ }
    controls();
  }
  instant.onclick = () => setMode(false);
  confirm.onclick = () => setMode(true);
  // A focused button can remain the Enter target after wheel-scrolling back
  // into the text. Check at activation as well as on scroll (an async event).
  function visibleChoice(button: Element) {
    const area = feed.getBoundingClientRect(), row = button.getBoundingClientRect();
    return Math.min(row.bottom, area.bottom) - Math.max(row.top, area.top) >= 15;
  }
  function controls() {
    const busy = !!selected && sending.has(selected.uuid);
    const active = Boolean(recorder);
    const compact = root.classList.contains("compact");
    const name = selected?.name ?? "";
    const last = state?.messages.at(-1);
    const approval = /waiting_?approval/i.test(last?.status ?? "");
    const previous = selected && dispatched.get(selected.uuid);
    const result = previous && (!state?.revision || previous.revision === state.revision) ? previous.status : undefined;
    mic.disabled = !!pending || (!active && !canReply(state));
    mic.setAttribute("aria-pressed", String(active));
    const directLabel = say("语音派任务 · 说完自动发送", "Dictate a task · Auto-send after speech");
    const reviewLabel = say("语音派任务 · 先确认再发送", "Dictate a task · Review before sending");
    mic.title = active ? say("取消录音", "Cancel dictation") : reviewFirst ? reviewLabel : directLabel;
    mic.setAttribute("aria-label", mic.title);
    get(".mic-label").textContent = active ? say("取消", "Cancel")
      : compact ? say("语音", "Dictate") : say("语音派任务", "Dictate");
    hint.textContent = active && !listening ? say("正在准备麦克风…", "Starting microphone…")
      : active ? reviewFirst ? say("正在听，说完先确认", "Listening · Review next")
        : say("正在听，说完自动发给 ", "Listening · Auto-send to ") + name
      : busy ? say("正在发送…", "Sending…")
      : result === "uncertain" ? say("请点大头像核对是否已发出", "Check the session before sending again")
      : result === "draft" ? say("主窗口可能留有草稿，请点大头像核对", "Check the draft in the main window")
      : last?.status === "needs_auth" && !state?.revision ? say("登录已失效，点大头像重新登录", "Open the session to sign in again")
      : approval ? say("有待确认的操作，请点大头像处理", "Open the full session to review this request")
      : failed || !state ? "" : state.source === "offline" || state.source === "unloaded" ? ""
      : last?.status && /^(?:sending|queued|streaming)$/.test(last.status) ? say("等待 Muse 回复", "Waiting for Muse")
      : mic.disabled ? say("点大头像进入会话", "Open session to reply")
      : "";
    hint.title = hint.textContent;
    hint.hidden = !hint.textContent;
    mode.hidden = !hint.hidden || mic.disabled || active;
    mode.setAttribute("aria-label", say("语音发送方式", "Dictation send mode"));
    instant.textContent = say("立即发", "Auto");
    confirm.textContent = say("先确认", "Review");
    instant.title = directLabel;
    confirm.title = reviewLabel;
    instant.setAttribute("aria-pressed", String(!reviewFirst));
    confirm.setAttribute("aria-pressed", String(reviewFirst));
    if (pending) {
      review.setAttribute("aria-label", say("确认发送", "Review message"));
      get(".recipient").textContent = say("发送给 ", "To ") + name;
      discard.textContent = say("取消", "Cancel");
      send.textContent = say("发送", "Send");
    }
    refresh.title = say("刷新消息", "Refresh messages");
    refresh.setAttribute("aria-label", refresh.title);
    refresh.setAttribute("aria-busy", String(loading));
    jump.textContent = say("回到最新消息 ↓", "Latest ↓");
    for (const b of feed.querySelectorAll<HTMLButtonElement>(".choice")) b.disabled = !canReply(state) || active || !!pending;
  }

  function cancelRecording() {
    const ticket = recorder;
    if (!ticket) return false;
    recorder = null;
    controls();
    void api.cancel(ticket).catch(() => {});
    return true;
  }

  function closeReview() {
    pending = undefined;
    review.hidden = true;
    get(".review-text").textContent = "";
    get(".recipient").textContent = "";
    controls();
  }
  function cancelInput() {
    if (!pending) return cancelRecording();
    closeReview();
    return true;
  }
  discard.onclick = () => {
    if (!pending) return;
    closeReview();
    feed.focus({preventScroll:true});
  };
  send.onclick = () => {
    if (!pending) return;
    const { data, text } = pending;
    closeReview();
    void reply(data, text);
  };

  function draw(follow = false) {
    const data = state;
    const current = selected;
    const compact = root.classList.contains("compact");
    const last = data?.messages.at(-1);
    title.textContent = data?.topic || (compact ? "" : current?.name ?? "");
    get(".last-time").textContent = last?.createdAtMs ? stamp(last.createdAtMs, english) : "";
    title.title = title.textContent;
    const position = feed.scrollTop;
    const end = follow || feed.scrollHeight - position - feed.clientHeight < 44;
    const fragment = document.createDocumentFragment();
    if (!data?.messages.length) {
      const text = failed ? say("消息暂时无法读取，点右上角刷新重试", "Couldn’t load messages. Try refreshing.")
        : !data ? say("正在读取消息…", "Loading messages…")
        : data.source === "offline" ? say("此会话尚未登录，点大头像进入 AgentMe", "Open this session in AgentMe to sign in")
        : data.source === "unloaded" && wakeUntil > 0 ? say("正在加载这个 Muse 的消息…", "Loading this Muse’s messages…")
        : data.source === "unloaded" ? say("消息未加载，点大头像在 AgentMe 中打开", "Open this session in AgentMe to load its messages")
        : data.source === "web" ? say("网页中还没有可显示的消息", "No readable messages on the current page")
        : say("这个话题还没有消息", "No messages in this topic yet");
      fragment.append(element("div", "no-messages", text));
    } else if (current) {
      if (!compact && data.truncated) fragment.append(element("div", "earlier", say("点大头像查看更早的消息", "Open session for older messages")));
      data.messages.forEach((item, i) => {
        if (compact && i < data.messages.length - 1) return;
        const last = i === data.messages.length - 1;
        const row = element("article", "turn " + item.role);
        if (!compact && item.role === "assistant") {
          const face = element("span", "face");
          portrait(face, current);
          row.append(face);
        }
        const body = element("div", "message");
        const name = item.role === "user" ? say("我", "You") : item.role === "assistant" ? current.name : "";
        const meta = element("div", "meta");
        if (name) meta.append(element("b", "sender", name));
        if (item.createdAtMs) meta.append(element("time", "time", stamp(item.createdAtMs, english)));
        if (!compact && meta.childElementCount) body.append(meta);
        if (compact && item.role === "user") body.append(element("span", "progress", say("我发出的消息", "My message")));
        const full = textFor(item, say);
        const complete = data.source === "web" ? data.allowChoices === true : item.status === "done";
        const ask = last && complete && item.role === "assistant" && canReply(data) && !item.attachments?.length
          ? question(full) : undefined;
        const text = ask?.prompt ?? full;
        if (text) {
          const bubble = element("div", "bubble", text);
          if (compact && text.length <= 16_000 && /\n\s*\n/.test(text) && !/\x60{3}|~~~/.test(text)) {
            // Preserve the real paragraph boundaries, with less than a full
            // empty line between them at desktop widget size.
            const paragraphs = text.split(/\r?\n(?:[ \t]*\r?\n)+/);
            bubble.replaceChildren(...paragraphs.map(p => element("div", "paragraph", p)));
          }
          body.append(bubble);
        }
        if (ask) {
          const choices = element("div", "choices");
          for (const answer of ask.answers) {
            const choice = element("button", "choice");
            choice.type = "button";
            choice.append(element("span", "choice-key", answer.key), choiceText(answer.text));
            choice.title = say("直接回复 · ", "Reply · ") + answer.text;
            choice.onclick = () => {
              if (!recorder && feed.contains(choice) && visibleChoice(choice)) {
                void reply(data, answer.key + ". " + answer.text);
              }
            };
            choices.append(choice);
          }
          body.append(choices);
        }
        if (/^(?:queued|sending|streaming)$/i.test(item.status ?? "")) {
          body.append(element("span", "progress", say("正在回复…", "Replying…")));
        } else if (/^(?:failed|error|cancelled|canceled|needs_auth)$/i.test(item.status ?? "")) {
          body.append(element("span", "progress", say("未完成，点大头像查看", "Not completed · Open session for details")));
        } else if (!text && item.status === "waiting_approval") {
          body.append(element("span", "progress", say("等待确认", "Awaiting confirmation")));
        }
        row.append(body);
        fragment.append(row);
      });
    }
    if (follow) atBottom = false;
    feed.replaceChildren(fragment);
    feed.scrollTop = compact ? (follow ? 0 : position) : end ? feed.scrollHeight : position;
    jump.hidden = compact || end;
    controls();
    reader.layout(follow);
  }

  // A fast scroll through avatars must not wake every account. Try once when
  // the selection settles, never from a quota update or an idle refresh.
  function prepare(data: History) {
    if (data.source !== "unloaded") {
      window.clearTimeout(wakeTimer);
      wakeUntil = -1;
      return;
    }
    if (wakeUntil > 0 && wakeUntil <= Date.now()) { wakeUntil = -1; return; }
    if (wakeUntil || document.hidden || selected?.offline) return;
    const current = selection;
    wakeUntil = Date.now() + 12000;
    wakeTimer = window.setTimeout(async () => {
      if (current !== selection || state?.source !== "unloaded" || selected?.uuid !== data.uuid) return;
      if (document.hidden) { wakeUntil = 0; return; }
      try {
        await api.prewarm(data.uuid);
      } catch {
        if (selection === current && state?.source === "unloaded") {
          wakeUntil = -1;
          draw();
          schedule();
        }
      }
    }, 400);
  }

  function schedule() {
    window.clearTimeout(poll);
    if (!selected || document.hidden || selected.offline) return;
    // Lightweight chat pushes updates. Web mode can only read a page already in memory.
    const delay = wakeUntil > 0 ? 1100 : state?.source === "direct" ? 30000 : state?.source === "web" ? 5000 : 9000;
    poll = window.setTimeout(() => void reload(), delay);
  }
  async function reload(onViewed?: () => void, requested = false) {
    // When AppKit orders the card forward without activating the manager,
    // WebKit can still report the page as hidden. Fulfil the one-shot read.
    // Keep automatic polling, prewarming and read receipts visibility-gated.
    if (!selected || (!requested && document.hidden)) return;
    if (loading) { again = true; requestedAgain ||= requested; return; }
    const uuid = selected.uuid;
    const seq = ++latest;
    loading = true;
    refresh.setAttribute("aria-busy", "true");
    window.clearTimeout(poll);
    try {
      const next = await api.read(uuid, root.classList.contains("compact"));
      if (seq !== latest || selected?.uuid !== uuid) return;
      if (next.uuid !== uuid) throw new Error("mismatched session");
      const switched = state?.source !== next.source || state?.topic !== next.topic || state?.topicId !== next.topicId;
      const newMessage = root.classList.contains("compact") ? !sameTurn(state, next) : switched;
      if ((switched || state?.revision !== next.revision) && cancelInput()) {
        feedback(say("会话有变化，本次未发送", "Session changed · Nothing sent"));
      }
      if (next.revision && next.revision !== dispatched.get(uuid)?.revision) dispatched.delete(uuid);
      const beforeWake = wakeUntil;
      prepare(next);
      const changed = failed || wakeUntil !== beforeWake || JSON.stringify(state) !== JSON.stringify(next);
      state = next;
      failed = false;
      if (changed) draw(newMessage);
      // Only an explicit portrait click can acknowledge a reply. Polling,
      // switching accounts and empty/unloaded results never consume unread.
      const last = next.messages.at(-1);
      const complete = next.source === "direct" ? last?.status === "done"
        : next.source === "web" && next.allowChoices === true && (!last?.status || last.status === "done");
      if (onViewed && !document.hidden && feed.clientHeight && !again &&
        complete && last?.role === "assistant" && textFor(last, say)) onViewed();
    } catch {
      if (seq !== latest) return;
      cancelInput();
      state = undefined;
      failed = true;
      window.clearTimeout(wakeTimer);
      wakeUntil = -1;
      draw(true);
    } finally {
      if (seq === latest) {
        loading = false;
        controls();
        if (again) {
          const explicit = requestedAgain;
          again = requestedAgain = false;
          void reload(undefined, explicit);
        } else schedule();
      }
    }
  }

  async function reply(data: History, raw: string, reviewRequired = false) {
    if (pending || recorder || !canReply(data) || data.revision !== state?.revision || data.source !== state?.source || !data.revision) return;
    const text = raw.trim().replace(/\s+/g, " ");
    if (!text || Array.from(text).length > 280) {
      feedback(say("请说一句简短的任务，本次未发送", "Try a shorter task. Nothing sent."));
      return;
    }
    if (reviewRequired) {
      pending = { data, text };
      get(".review-text").textContent = text;
      get(".feedback").hidden = true;
      review.hidden = false;
      controls();
      reviewBody.scrollTop = 0;
      reviewBody.focus({preventScroll:true});
      return;
    }
    const {uuid, source, revision} = data;
    sending.add(uuid);
    controls();
    try {
      await api.reply({uuid, source, revision, text});
      dispatched.set(uuid, {revision, status: "submitted"});
      if (selected?.uuid === uuid) feedback(source === "web" ? say("已在网页中点击发送", "Submitted in the web session")
        : say("已提交给 ", "Sent to ") + selected.name);
    } catch (reason) {
      if (reason === "uncertain" || reason === "draft") {
        dispatched.set(uuid, {revision, status: reason});
      }
      if (selected?.uuid === uuid) {
        feedback(reason === "uncertain" ? say("发送结果未知，请点大头像核对", "Unconfirmed · Check the full session")
          : reason === "draft" ? say("未能发送，主窗口可能留有草稿", "Not sent · Check the draft")
          : say("未能发送，请刷新或点大头像查看", "Couldn’t send · Refresh or open the session"));
      }
    } finally {
      sending.delete(uuid);
      if (selected?.uuid === uuid) {
        draw();
        void reload();
      }
    }
  }

  mic.onclick = async () => {
    if (pending || cancelRecording()) return;
    const data = state;
    if (!data || !canReply(data)) return;
    const ticket = Array.from(crypto.getRandomValues(new Uint32Array(4)), n => n.toString(16).padStart(8,"0")).join("");
    recorder = ticket;
    listening = false;
    controls();
    try {
      const text = await api.listen(ticket, english);
      if (recorder !== ticket) return;
      recorder = null;
      await reply(data, text, reviewFirst);
    } catch (error) {
      if (recorder !== ticket) return;
      recorder = null;
      if (error !== "cancelled") feedback(error === "denied" ? say("请在系统设置中允许麦克风和语音识别", "Allow microphone and speech recognition in system settings")
        : error === "unavailable" ? say("本机语音识别不可用，请检查语音语言包", "Check your local speech language pack")
        : say("没听清，本次未发送", "No clear speech · Nothing sent"));
    } finally { controls(); }
  };
  refresh.onclick = () => {
    if (wakeUntil < 0 && (failed || state?.source === "unloaded")) wakeUntil = 0;
    void reload(undefined, true);
  };
  feed.onscroll = () => {
    const choice = feed.querySelector(".choice:focus");
    if (choice && !visibleChoice(choice)) feed.focus({preventScroll:true});
    const distance = feed.scrollHeight - feed.scrollTop - feed.clientHeight;
    atBottom = feed.scrollTop > 0 && distance <= 1;
    jump.hidden = root.classList.contains("compact") || distance < 44;
    reader.sync();
  };
  jump.onclick = () => { feed.scrollTop = feed.scrollHeight; jump.hidden = true; };
  window.addEventListener("pagehide", cancelInput);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) { window.clearTimeout(poll); cancelInput(); }
    else void reload();
  });
  window.addEventListener("focus", () => { if (!recorder) void reload(); });
  return {
    select(item: CardSession | undefined, en: boolean, onViewed?: () => void) {
      const changed = selected?.uuid !== item?.uuid || selected?.offline !== item?.offline;
      const repaint = selected?.avatar !== item?.avatar || selected?.name !== item?.name || english !== en;
      selected = item;
      english = en;
      if (changed) {
        ++latest;
        ++selection;
        window.clearTimeout(wakeTimer);
        wakeUntil = 0;
        window.clearTimeout(poll);
        window.clearTimeout(debounce);
        debounce = undefined;
        lastWebUpdate = -Infinity;
        cancelInput();
        state = undefined;
        failed = loading = again = requestedAgain = false;
        draw(true);
        if (item) void reload(onViewed, true);
      } else if (repaint) draw();
      else controls();
    },
    refresh() { void reload(undefined, true); },
    resize() { draw(true); if (selected) void reload(); },
    keepReadingPosition() {
      reader.layout(false);
      // Resizing between widget sizes can push a focused reply out of view.
      // Keep the same button (and its reply target) in place, without reloading.
      const choice = feed.querySelector<HTMLElement>(".choice:focus");
      if (choice) choice.scrollIntoView({block:"nearest", inline:"nearest"});
      else if (atBottom) feed.scrollTop = feed.scrollHeight;
      reader.sync();
    },
    invalidate(uuid: string | null) {
      if (!selected || (uuid && uuid !== selected.uuid)) return;
      // A web completion may race the first read, a transient page error or
      // the WebView becoming ready. Never warm a hidden page or revive a logout.
      const awaitingWeb = !selected.offline && (!state || state.source === "unloaded");
      if (state?.source === "web" || (uuid && awaitingWeb)) {
        // WebKit can pause timers on an expanded, occluded card. Read the
        // matching completion immediately and coalesce duplicate events.
        const now = performance.now();
        if (!uuid || now - lastWebUpdate < 160) return;
        lastWebUpdate = now;
        void reload(undefined, true);
        return;
      }
      if (debounce !== undefined) return;
      debounce = window.setTimeout(() => { debounce = undefined; void reload(); }, 160);
    },
    listening(ticket: string) {
      if (recorder !== ticket) return;
      listening = true;
      controls();
    },
    canCollapse() {
      if (pending) feedback(say("请先发送或取消这段语音", "Send or cancel the transcript first"));
      else if (cancelRecording()) feedback(say("已取消录音，未发送。再次点击可收起", "Recording cancelled. Click again to collapse"));
      else if (sending.size) feedback(say("正在发送，请稍候", "Sending… Please wait"));
      else return true;
      return false;
    },
    cancelInput,
  };
}
