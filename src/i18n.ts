export type AppLanguage = "zh-CN" | "en";

const LANGUAGE_STORAGE_KEY = "maam_language";

type BackendPatternRule = readonly [RegExp, (...args: string[]) => string];

let translations: Readonly<Record<string, string>> = {};
let backendExactEn: Readonly<Record<string, string>> = {};
let backendPatternRules: ReadonlyArray<BackendPatternRule> = [];
let enLoaded = false;
let enLoadPromise: Promise<boolean> | null = null;

/**
 * Lazily loads the English locale bundle (UI strings + backend exact/pattern tables)
 * only when `lang === "en"`, keeping Chinese cold starts completely free of the ~120 KB
 * English dictionary. Returns `true` if the bundle was newly loaded during this call.
 */
export async function ensureLocaleLoaded(lang: AppLanguage = language): Promise<boolean> {
  if (lang !== "en" || enLoaded) return false;
  if (!enLoadPromise) {
    enLoadPromise = import("./locales/en")
      .then((mod) => {
        translations = mod.english;
        backendExactEn = mod.backendExactEn ?? {};
        backendPatternRules = mod.createBackendPatternRulesEn
          ? mod.createBackendPatternRulesEn(tBackend)
          : [];
        enLoaded = true;
        return true;
      })
      .catch((err) => {
        enLoadPromise = null;
        throw err;
      });
  }
  return enLoadPromise;
}

export async function ensureLanguageLoaded(lang: AppLanguage = language): Promise<void> {
  await ensureLocaleLoaded(lang);
}

export function isLocaleLoaded(lang: AppLanguage = language): boolean {
  return lang !== "en" || enLoaded;
}

function loadLanguage(): AppLanguage {
  try {
    if (typeof localStorage !== "undefined") {
      const saved = localStorage.getItem(LANGUAGE_STORAGE_KEY);
      if (saved === "zh-CN" || saved === "en") return saved;
    }
  } catch {
  }
  if (typeof navigator !== "undefined" && typeof navigator.language === "string") {
    return /^zh(?:-|$)/i.test(navigator.language) ? "zh-CN" : "en";
  }
  return "zh-CN";
}

function syncDocumentLanguageMeta(next: AppLanguage): void {
  if (typeof document === "undefined") return;
  if (document.documentElement) {
    document.documentElement.lang = next;
  }
  document.title = next === "en" ? "AgentMe · AI Account Cockpit" : "AgentMe";
}

let language = loadLanguage();
syncDocumentLanguageMeta(language);

export function getLanguage(): AppLanguage {
  return language;
}

export function setLanguage(next: AppLanguage): void {
  language = next;
  syncDocumentLanguageMeta(next);
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(LANGUAGE_STORAGE_KEY, next);
    }
  } catch {
  }
}

export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

type MessageValue = string | number | boolean | null | undefined;

function interpolate(message: string, values: MessageValue[]): string {
  if (values.length === 0) return message;
  return message.replace(/\{(\d+)\}/g, (placeholder, index) =>
    Number(index) < values.length ? String(values[Number(index)]) : placeholder
  );
}

export function t(source: string, ...values: MessageValue[]): string {
  const message = language === "en" && Object.hasOwn(translations, source) ? translations[source] : source;
  return interpolate(message, values);
}

export function tHtml(source: string, ...values: MessageValue[]): string {
  const message = language === "en" && Object.hasOwn(translations, source) ? escapeHtml(translations[source]) : source;
  return interpolate(message, values);
}

const CJK_RE = /[\u4e00-\u9fff]/;

export function tBackend(source: string): string {
  if (language !== "en" || !source || !CJK_RE.test(source)) {
    return source;
  }
  const trimmed = source.trim();
  if (Object.hasOwn(translations, trimmed)) {
    return translations[trimmed];
  }
  if (Object.hasOwn(backendExactEn, trimmed)) {
    return backendExactEn[trimmed];
  }
  for (const [re, formatter] of backendPatternRules) {
    const match = trimmed.match(re);
    if (match) {
      return formatter(...match);
    }
  }
  return source;
}

export function tError(err: unknown): string {
  return tBackend(String(err));
}
