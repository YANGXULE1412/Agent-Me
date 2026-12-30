// Offline, generated solid-color test pixels only. No profile or network access.
import { readFileSync } from "node:fs";
import { build } from "vite";
import { runCardFixture } from "./muse-card-browser.mjs";

async function test({avatarTone, portraitTheme}) {
  let checks = 0;
  function expect(ok, message) {
    if (!ok) throw new Error(message);
    checks++;
  }
  const root = document.querySelector("main");
  const sync = portraitTheme(root);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 48;
  const ctx = canvas.getContext("2d", {willReadFrequently: true});
  const fill = (color, x = 0, y = 0, w = 48, h = 48) => {
    ctx.fillStyle = color;
    ctx.fillRect(x,y,w,h);
  };
  const tone = () => avatarTone(ctx.getImageData(0,0,48,48).data);
  // Deterministic image loading for Chrome's virtual clock. Use a canvas
  // as a real drawImage source and explicitly fire late completion events.
  const img = (complete = true) => {
    const portrait = document.createElement("canvas");
    portrait.width = portrait.height = 48;
    portrait.getContext("2d").drawImage(canvas,0,0);
    portrait.setAttribute("src", canvas.toDataURL());
    Object.assign(portrait, {naturalWidth:48, naturalHeight:48, complete});
    return portrait;
  };
  function luminance(color) {
    fill(color,0,0,1,1);
    const linear = x => x <= .04045 ? x/12.92 : ((x+.055)/1.055)**2.4;
    const [r,g,b] = [...ctx.getImageData(0,0,1,1).data].map(x=>linear(x/255));
    return .2126*r + .7152*g + .0722*b;
  }
  function contrast(selector) {
    const button = getComputedStyle(root.querySelector(selector));
    const a = luminance(button.color), b = luminance(button.backgroundColor);
    return (Math.max(a,b)+.05)/(Math.min(a,b)+.05);
  }
  expect(!tone(), "transparent fallback");
  fill("#dddddd");
  fill("#ff0000",0,0,6,6);
  expect(!tone(), "white, grey and clipped corners do not tint");
  fill("#ded0b9");
  fill("#90ac24",17,6,14,6);
  expect(tone()==="leaf", "a sprout can stand out from a cream portrait");
  fill("#87aac6");
  fill("#ffa417",20,20,8,6);
  expect(tone()==="sky", "a small orange detail cannot take over a blue portrait");

  const colors = {
    coral:"#e93f55", orange:"#ff8422", honey:"#edc700", leaf:"#8eb639", green:"#00af54",
    teal:"#20b2aa", sky:"#46a2ee", blue:"#2d55cf", violet:"#9745ef", berry:"#c7349c",
  };
  const controls = new Map();
  for (const [expected, color] of Object.entries(colors)) {
    fill(color);
    const portrait = img();
    sync(portrait);
    expect(root.dataset.portrait === expected, expected + " palette");
    for (const mode of ["dark","light"]) {
      root.dataset.theme = mode;
      const signature = [".mic",".choice-key",".choices",".mini i"].map(q=>getComputedStyle(root.querySelector(q)).backgroundColor).join("/");
      if (!controls.has(mode)) controls.set(mode,signature);
      expect(controls.get(mode)===signature, "large surfaces should stay neutral in " + mode);
      const amount = luminance(getComputedStyle(root.querySelector(".amount")).color);
      const paper = luminance(getComputedStyle(root).backgroundColor);
      expect((Math.max(amount,paper)+.05)/(Math.min(amount,paper)+.05)>=4.5, expected + " " + mode + " balance contrast");
      for (const selector of [".mic",".choice-key"]) {
        expect(contrast(selector) >= 4.5, expected + " " + mode + " " + selector + " contrast");
      }
    }
  }
  fill("#f92210");
  const previous = img(false);
  sync(previous);
  fill("#3476bd");
  const current = img(false);
  sync(current);
  current.dispatchEvent(new Event("load"));
  previous.dispatchEvent(new Event("load"));
  expect(root.dataset.portrait === "sky", "late decode must not override the next portrait");
  sync(null);
  expect(!root.dataset.portrait && !root.style.getPropertyValue("--portrait-ink"), "no color inherited after clearing");
  sync(current);
  expect(root.dataset.portrait === "sky", "cached portrait");
  fill("#b0b0b0");
  const empty = img();
  sync(empty);
  expect(!root.dataset.portrait, "neutral portrait uses fallback");
  return checks;
}

const [result] = await build({
  configFile:false, logLevel:"error",
  build:{write:false,lib:{entry:"src/museCard/theme.ts",formats:["iife"],name:"Theme"},
    rollupOptions:{output:{inlineDynamicImports:true}}},
});
const css = readFileSync(new URL("../src/museCard/style.css",import.meta.url),"utf8");
const html = '<!doctype html><meta charset="utf-8">' +
  '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; img-src data:; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'">' +
  '<style>'+css+'</style><main class="muse-card compact"><button class="mic"></button><div class="choices"><span class="choice-key"></span></div><div class="quota"><b class="amount"></b></div><div class="mini"><i></i></div></main><output></output><script>'+
  result.output[0].code + '\n(' + test.toString() + ')(Theme).then(n=>document.querySelector("output").textContent="passed "+n,'+
  'e=>document.querySelector("output").textContent="failed "+e.message)</script>';
await runCardFixture("Muse card portrait colors",html);
