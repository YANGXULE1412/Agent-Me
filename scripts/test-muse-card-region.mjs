import assert from "node:assert/strict";
import { build } from "vite";

const [bundle] = await build({
  configFile: false, logLevel: "error",
  build: { write: false, lib: { entry: "src/museCard/region.ts", formats: ["es"] } },
});
const { cardRegion } = await import("data:text/javascript;base64," + Buffer.from(bundle.output[0].code).toString("base64"));

let checks = 0;
function check(label, expected) {
  assert.equal(cardRegion(label), expected, JSON.stringify(label));
  checks++;
}

for (const [code, labels] of Object.entries({
  SG: ["新加坡 02", "🇸🇬 新加坡 · 02 · 容灾", "Singapore 02", "ＳＧ－０２", "SG01", "SG · Failover"],
  JP: ["日本 · 东京 01", "🇯🇵東京", "日 本 · 大阪 2", "Japan-01", "ToKyO", "[JP] 01", "日本 CN2 GIA"],
  US: ["美国 · 西雅图 03", "洛杉磯 01", "USA", "United States", "New York", "Los-Angeles", "US-West", "🇺🇸 02"],
  HK: ["中国香港", "中國 · 香港 01", "香港特別行政區", "China Hong Kong", "HongKong", "🇭🇰 香港 · 01", "HK 10 GB"],
  MO: ["中国澳门", "中國澳門", "Macau", "Macao"],
  TW: ["中国台湾", "中國臺灣", "台北 01", "Taipei"],
  CN: ["中国 · 上海", "Shenzhen"],
  GB: ["英国", "London", "UK", "GB", "🇬🇧 03"],
  DE: ["法兰克福 03", "Frankfurt", "DE · 02 · Failover"],
  KR: ["首尔", "韓國", "South Korea"],
  CA: ["温哥华", "Toronto 01"],
  NL: ["荷兰", "Amsterdam"],
  IN: ["印度", "Mumbai"],
  ID: ["印度尼西亚", "Indonesia"],
  IT: ["罗马", "Milan"],
  RO: ["罗马尼亚", "Romania"],
  NZ: ["New Zealand"],
  FI: ["赫尔辛基"],
  ZA: ["South Africa"],
  IS: ["🇮🇸", "[IS] 03"],
  CL: ["🇨🇱", "CL"],
})) {
  for (const label of labels) check(label, code);
}

for (const label of [
  "", "   ", "—", "Unknown", "跟随系统", "独立代理", "节点不可用", "代理池", "手动节点",
  "System default", "Dedicated proxy", "Manual nodes", "Unavailable", "Proxies · Failover",
  "Automatic", "Default route", "Network", "Business", "AUS", "JapanEast", "NotTokyo",
  "Parisian", "singaporean", "help us", "sign in", "host-HKABC-01", "USwest", "平台中心",
  "01", "10GB", "10 GB", "CN2 GIA", "🇯", "🇿🇿", "🇪🇺", "🇺🇳", "ZZ", "EU",
  "美国 · 东京", "新加坡转日本", "Paris / London", "JP-HK", "SG 01 → HK 02",
  "🇯🇵 東京 🇸🇬", "🇭🇰 Tokyo", "🇺🇸 JP", "US · Seattle · Singapore", "Paris Tokyo",
]) check(label, null);

// All ISO flags and explicit codes must agree, even when no local city alias exists.
let assigned = 0;
for (let a = 65; a <= 90; a++) {
  for (let b = 65; b <= 90; b++) {
    const code = String.fromCharCode(a, b);
    const flag = String.fromCodePoint(a - 65 + 0x1f1e6, b - 65 + 0x1f1e6);
    const region = cardRegion(flag);
    if (region) {
      assert.equal(region, code);
      assigned++;
    }
    check(code, code === "UK" ? "GB" : region);
  }
}
assert.equal(assigned, 249);
console.log("Muse card region labels passed", checks, "checks across", assigned, "ISO regions");
