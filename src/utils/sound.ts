import { invoke } from "@tauri-apps/api/core";
import { REPLY_SOUND_PRESETS } from "../constants/ui";

export type ReplySoundSettingsSlice = {
  replySoundVolume?: number;
  replySoundPreset?: string | null;
  replySoundCustomName?: string | null;
  replySoundCustomDataUrl?: string | null;
};

let cachedCustomAudioDataUrl: string | null | undefined = undefined;
let inflightCustomAudioFetch: Promise<string | null> | null = null;

export function invalidateCachedCustomReplySound(): void {
  cachedCustomAudioDataUrl = undefined;
  inflightCustomAudioFetch = null;
}

export async function resolveCustomReplySoundDataUrl(
  settings?: ReplySoundSettingsSlice | null
): Promise<string | null> {
  const inline = settings?.replySoundCustomDataUrl;
  if (inline && inline.startsWith("data:audio/")) {
    return inline;
  }
  if (!settings?.replySoundCustomName) {
    return null;
  }
  if (cachedCustomAudioDataUrl !== undefined) {
    return cachedCustomAudioDataUrl;
  }
  if (!inflightCustomAudioFetch) {
    inflightCustomAudioFetch = invoke<string | null>("get_custom_reply_sound_data_url")
      .then((res) => {
        cachedCustomAudioDataUrl =
          typeof res === "string" && res.startsWith("data:audio/") ? res : null;
        return cachedCustomAudioDataUrl;
      })
      .catch(() => null)
      .finally(() => {
        inflightCustomAudioFetch = null;
      });
  }
  return inflightCustomAudioFetch;
}

let soundSettingsProvider: () => ReplySoundSettingsSlice | null | undefined = () => null;

export function setSoundSettingsProvider(
  provider: () => ReplySoundSettingsSlice | null | undefined
): void {
  soundSettingsProvider = provider;
}

export function resolveReplySoundPreset(id?: string | null) {
  const normalized = (id || "").trim().toLowerCase();
  return REPLY_SOUND_PRESETS.find((item) => item.id === normalized) ?? REPLY_SOUND_PRESETS[0];
}

let sharedNotifyAudioCtx: AudioContext | null = null;
let sharedNotifyAudioEl: HTMLAudioElement | null = null;
let sharedNotifyAudioStopTimer: number | null = null;
let lastReplySoundAt = 0;

export function ensureNotifyAudioContext(): AudioContext | null {
  try {
    const Ctor =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctor) return null;
    if (!sharedNotifyAudioCtx || sharedNotifyAudioCtx.state === "closed") {
      sharedNotifyAudioCtx = new Ctor();
    }
    if (sharedNotifyAudioCtx.state === "suspended") {
      void sharedNotifyAudioCtx.resume().catch(() => {});
    }
    return sharedNotifyAudioCtx;
  } catch {
    return null;
  }
}

export async function playBuiltInChime(vol: number): Promise<void> {
  const ctx = ensureNotifyAudioContext();
  if (!ctx || vol <= 0) return;
  if (ctx.state === "suspended") {
    try {
      await ctx.resume();
    } catch {
    }
  }
  const t0 = ctx.currentTime;
  const master = ctx.createGain();
  master.gain.setValueAtTime(1, t0);
  const compressor = ctx.createDynamicsCompressor();
  compressor.threshold.setValueAtTime(-12, t0);
  compressor.knee.setValueAtTime(12, t0);
  compressor.ratio.setValueAtTime(6, t0);
  master.connect(compressor);
  compressor.connect(ctx.destination);

  const playNote = (
    freq: number,
    startOffset: number,
    duration: number,
    mainPeak: number,
    harmonicPeak: number
  ) => {
    const osc = ctx.createOscillator();
    const osc2 = ctx.createOscillator();
    const g1 = ctx.createGain();
    const g2 = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.setValueAtTime(freq, t0 + startOffset);
    osc2.type = "sine";
    osc2.frequency.setValueAtTime(freq * 2, t0 + startOffset);

    g1.gain.setValueAtTime(0.0001, t0 + startOffset);
    g1.gain.exponentialRampToValueAtTime(Math.max(0.001, mainPeak), t0 + startOffset + 0.014);
    g1.gain.exponentialRampToValueAtTime(0.0001, t0 + startOffset + duration);

    g2.gain.setValueAtTime(0.0001, t0 + startOffset);
    g2.gain.exponentialRampToValueAtTime(Math.max(0.001, harmonicPeak), t0 + startOffset + 0.012);
    g2.gain.exponentialRampToValueAtTime(0.0001, t0 + startOffset + duration * 0.85);

    osc.connect(g1);
    osc2.connect(g2);
    g1.connect(master);
    g2.connect(master);
    osc.start(t0 + startOffset);
    osc2.start(t0 + startOffset);
    osc.stop(t0 + startOffset + duration + 0.03);
    osc2.stop(t0 + startOffset + duration + 0.03);
  };

  playNote(880, 0, 0.18, 0.58 * vol, 0.24 * vol);
  playNote(1318.51, 0.11, 0.28, 0.62 * vol, 0.24 * vol);
}

export function playReplyNotificationSound(
  force = false,
  override?: {
    volume?: number;
    preset?: string | null;
    customName?: string | null;
    customDataUrl?: string | null;
    clearCustom?: boolean;
  }
): void {
  const now = Date.now();
  if (!force && now - lastReplySoundAt < 1200) return;
  lastReplySoundAt = now;

  const currentSettings = soundSettingsProvider();
  const rawVol = override?.volume ?? currentSettings?.replySoundVolume ?? 85;
  const vol = Math.max(0, Math.min(100, rawVol)) / 100;
  if (vol <= 0) return;

  const preset = resolveReplySoundPreset(
    override && "preset" in override ? override.preset : currentSettings?.replySoundPreset
  );

  void (async () => {
    let customDataUrl: string | null = null;
    if (override && override.clearCustom) {
      customDataUrl = null;
    } else if (override?.customDataUrl && override.customDataUrl.startsWith("data:audio/")) {
      customDataUrl = override.customDataUrl;
    } else if (override && "customName" in override) {
      if (override.customName) {
        customDataUrl = await resolveCustomReplySoundDataUrl({
          replySoundCustomName: override.customName,
          replySoundCustomDataUrl: override.customDataUrl ?? null,
        });
      }
    } else if (!override || !("customDataUrl" in override)) {
      customDataUrl = await resolveCustomReplySoundDataUrl(currentSettings);
    }

    const audioSrc =
      customDataUrl && customDataUrl.startsWith("data:audio/") ? customDataUrl : preset.src;

    try {
      if (sharedNotifyAudioStopTimer !== null) {
        clearTimeout(sharedNotifyAudioStopTimer);
        sharedNotifyAudioStopTimer = null;
      }
      if (sharedNotifyAudioEl) {
        sharedNotifyAudioEl.pause();
        sharedNotifyAudioEl.currentTime = 0;
      }
      const audio = new Audio(audioSrc);
      audio.volume = vol;
      sharedNotifyAudioEl = audio;
      sharedNotifyAudioStopTimer = window.setTimeout(() => {
        if (sharedNotifyAudioEl === audio) {
          audio.pause();
          audio.currentTime = 0;
        }
        sharedNotifyAudioStopTimer = null;
      }, 4000);
      await audio.play();
      return;
    } catch {
    }
    try {
      const ctx = ensureNotifyAudioContext();
      if (ctx) {
        if (ctx.state === "suspended") await ctx.resume();
        const res = await fetch(audioSrc);
        const buf = await res.arrayBuffer();
        const decoded = await ctx.decodeAudioData(buf);
        const src = ctx.createBufferSource();
        src.buffer = decoded;
        const gain = ctx.createGain();
        gain.gain.value = vol;
        src.connect(gain);
        gain.connect(ctx.destination);
        src.start(0, 0, Math.min(4, decoded.duration || 4));
        return;
      }
    } catch {
    }
    await playBuiltInChime(vol);
  })();
}
