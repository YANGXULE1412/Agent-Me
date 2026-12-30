// Color is taken from the portrait itself. Map it to tested ink/tint pairs so
// a very pale avatar cannot turn the controls into pale text on white.
const swatches = {
  coral: ["#b83e55", "#f08592"],
  orange: ["#af4c05", "#ff9c41"],
  honey: ["#8c5e00", "#eab737"],
  leaf: ["#367426", "#89c550"],
  green: ["#14734b", "#4ac085"],
  teal: ["#087272", "#3cbab8"],
  sky: ["#1265ae", "#52a9ed"],
  blue: ["#235bc8", "#7799fa"],
  violet: ["#6d46bf", "#aa8af3"],
  berry: ["#a73985", "#ed85c4"],
} as const;
type Tone = keyof typeof swatches;

function family(h: number): Tone {
  if (h < 15) return "coral";
  if (h < 43) return "orange";
  if (h < 58) return "honey";
  if (h < 109) return "leaf";
  if (h < 157) return "green";
  if (h < 190) return "teal";
  if (h < 216) return "sky";
  if (h < 251) return "blue";
  if (h < 295) return "violet";
  if (h < 341) return "berry";
  return "coral";
}

const size = 48;
export function avatarTone(pixels: Uint8ClampedArray): Tone | null {
  const totals = new Map<Tone,number>();
  let best: Tone | null = null, high = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    // The portrait is clipped to a circle in the UI. Ignore the unseen corners.
    const x = i / 4 % size + .5 - size / 2;
    const y = Math.floor(i / 4 / size) + .5 - size / 2;
    if (x*x + y*y > size*size/4 || pixels[i+3] < 153) continue;
    const r = pixels[i], g = pixels[i+1], b = pixels[i+2];
    const max = Math.max(r,g,b);
    const chroma = max - Math.min(r,g,b);
    if (chroma < 20 || max < 50) continue;
    const sector = max === r ? (g-b)/chroma : max === g ? (b-r)/chroma + 2 : (r-g)/chroma + 4;
    const hue = (sector * 60 + 360) % 360;
    const tone = family(hue);
    // Suppress beige backgrounds and cap saturated details like a tiny beak.
    // A small but vivid accessory can still distinguish a cream-colored Muse.
    const mutedWarm = hue >= 15 && hue < 45 && chroma/max < .45;
    const weight = Math.min(110, chroma) ** 2 * (mutedWarm ? .14 : 1);
    const total = (totals.get(tone) ?? 0) + weight;
    totals.set(tone, total);
    if (total > high) { best = tone; high = total; }
  }
  return high >= 12 * 100 ** 2 ? best : null;
}

function sample(image: HTMLImageElement) {
  if (!image.naturalWidth || !image.naturalHeight) return null;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d", {willReadFrequently:true});
  if (!ctx) return null;
  // Match the centered object-fit:cover crop of the visible portrait.
  const w = image.naturalWidth, h = image.naturalHeight, side = Math.min(w, h);
  ctx.drawImage(image, (w-side)/2, (h-side)/2, side, side, 0, 0, size, size);
  return avatarTone(ctx.getImageData(0, 0, size, size).data);
}

export function portraitTheme(root: HTMLElement) {
  let selected: HTMLImageElement | null = null;
  const cache = new Map<string, Tone | null>();
  function paint(tone: Tone | null) {
    if (!tone) {
      delete root.dataset.portrait;
      root.style.removeProperty("--portrait-ink");
      root.style.removeProperty("--portrait-tint");
      return;
    }
    const [ink,tint] = swatches[tone];
    root.style.setProperty("--portrait-ink", ink);
    root.style.setProperty("--portrait-tint", tint);
    root.dataset.portrait = tone;
  }
  return (image: HTMLImageElement | null) => {
    if (image === selected) return;
    selected = image;
    const src = image?.getAttribute("src");
    if (!image || !src?.startsWith("data:image/")) return paint(null);
    if (cache.has(src)) return paint(cache.get(src)!);
    function apply() {
      if (!image || selected !== image || !src) return;
      let tone: Tone | null = null;
      try { tone = sample(image); } catch { /* Keep the normal theme for unreadable images. */ }
      if (cache.size >= 16) cache.delete(cache.keys().next().value!);
      cache.set(src,tone);
      paint(tone);
    }
    if (image.complete) apply();
    else {
      image.addEventListener("load", apply, {once:true});
      image.addEventListener("error", apply, {once:true});
    }
  };
}
