// Keep all date arithmetic local to the card. A day without a time is not
// evidence that the subscription resets at midnight.
import type { CardSession } from "./model";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const months = ["jan","feb","mar","apr","may","jun","jul","aug","sep","oct","nov","dec"];
type Reset = Pick<CardSession, "resetAt" | "observedAt" | "reset">;
interface Countdown { text: string; brief?: string; next: number; }

function fixed(text: string): Countdown { return {text, next: Infinity}; }

function remaining(end: number, now: number, rounded = false): Countdown {
  const ms = end - now;
  if (ms <= 0) return fixed("—");
  if (ms < HOUR) return {text: "<1H", next: end};
  const hours = rounded ? Math.ceil(ms / HOUR) : Math.floor(ms / HOUR);
  const next = end - (rounded ? hours-1 : hours) * HOUR + 1;
  const unit = ms >= DAY ? DAY : HOUR;
  // Keep the estimate an upper bound, without saying "<2D" at exactly 48h.
  const brief = (ms % unit ? "<" : "") + Math.ceil(ms / unit) + (unit === DAY ? "D" : "H");
  return {text: Math.floor(hours / 24) + "D" + hours % 24 + "H", brief, next};
}

function dayIndex(d: Date) {
  // Calendar day differences must not shift on a 23- or 25-hour day.
  return Date.UTC(d.getFullYear(),d.getMonth(),d.getDate()) / DAY;
}

function localDate(value: string, ref: Date) {
  // English month names occur on the Muse plan page even with a Chinese UI.
  const normalized = value.replace(
    /^(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+(\d{1,2})(?:,\s*(\d{4}))?/i,
    (_, month: string, day: string, year?: string) =>
      (year ? year + "/" : "") + (months.indexOf(month.toLowerCase()) + 1) + "/" + day,
  ).replace(/[年月]/gu,"/").replace("日","").replace(/\s*\/\s*/g,"/").trim();
  const date = /^(?:(\d{4})[-/])?(\d{1,2})[-/](\d{1,2})$/.exec(normalized);
  if (date) {
    const [, year, m, d] = date;
    // Resolve a missing year against the observation, not each re-render.
    // Otherwise an expired December date could jump a full year in January.
    const years = year ? [+year] : [ref.getFullYear()-1, ref.getFullYear(), ref.getFullYear()+1];
    return years.map(y => new Date(y,+m-1,+d))
      .filter(v => v.getMonth()+1===+m && v.getDate()===+d)
      .sort((a,b) => Math.abs(+a-+ref) - Math.abs(+b-+ref))[0];
  }
  const day = /^(?:周|週|星期)([日天一二三四五六])$/.exec(value);
  const offset = day ? (("日一二三四五六".indexOf(day[1].replace("天","日")) - ref.getDay() + 7) % 7)
    : /^(?:明天|tomorrow)$/i.test(value) ? 1 : /^(?:今天|today)$/i.test(value) ? 0 : null;
  if (offset === null) return;
  return new Date(ref.getFullYear(),ref.getMonth(),ref.getDate()+offset);
}

export function resetCountdown(s: Reset, now = Date.now(), english = false): Countdown {
  if (s.resetAt && Number.isFinite(s.resetAt)) return remaining(s.resetAt,now);
  const raw = s.reset.trim()
    .replace(/^(?:weekly (?:limit|quota) resets?|每周限额将在|周限额重置时间|每周限額重設時間|週限額重設時間|将在|resets?)\s*[:：]?\s*(?:on\s+)?/i,"")
    .replace(/^on\s+/i,"").replace(/\s*(?:重置|重設)$/u,"").trim();
  const anchor = s.observedAt || now;
  const ref = new Date(anchor);
  const relative = raw.replace(/^(?:约|約|in\s+)?\s*~?/i, "").replace(/\s+/g,"")
    .replace(/天/g,"d").replace(/小时|小時/g,"h").replace(/分[钟鐘]?/g,"m").replace(/[后後]$/,"");
  const parts = /^(?:(\d{1,3})d)?(?:(\d{1,3})h)?(?:(\d{1,3})m)?$/i.exec(relative);
  if (relative && parts) {
    const [, days, hours, minutes] = parts;
    const end = anchor + Number(days||0)*DAY + Number(hours||0)*HOUR + Number(minutes||0)*60000;
    if (days && !hours && !minutes) {
      const left = Math.ceil((end-now)/DAY);
      return left > 0 ? {text: "≈" + left + "D", next: end-(left-1)*DAY} : fixed("—");
    }
    return remaining(end,now,!minutes);
  }
  if (/^(?:即将|即將|soon|resetting soon)$/i.test(raw)) return fixed("<1H");
  const time = /^(.*?)(?:\s+at)?\s*(\d{1,2}):(\d{2})\s*(am|pm)?$/i.exec(raw);
  const date = localDate(time ? time[1].trim() : raw,ref);
  if (!date) return fixed("—");
  if (time) {
    let hour = +time[2];
    const minute = +time[3];
    if (minute>59 || hour>23 || (time[4] && (hour<1 || hour>12))) return fixed("—");
    if (time[4]) hour = hour%12 + (time[4].toLowerCase()==="pm" ? 12 : 0);
    date.setHours(hour,minute,0,0);
    return remaining(+date, now);
  }
  const today = new Date(now);
  const days = dayIndex(date)-dayIndex(today);
  if (days<0) return fixed("—");
  return {text: days ? days + "D" : english ? "Today" : "今天", next: today.setHours(24,0,0,0)};
}
