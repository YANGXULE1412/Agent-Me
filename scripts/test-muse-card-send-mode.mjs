// Offline only. A fake speech service controls the exact recognition boundary.
import { readFileSync } from "node:fs";
import { build } from "vite";
import { runCardFixture } from "./muse-card-browser.mjs";

async function test({mountCard}) {
  let checks = 0;
  function check(ok, what) {
    if (!ok) throw Error(what);
    checks++;
  }
  const wait = (ms=0) => new Promise(done => setTimeout(done, ms));
  const root = document.querySelector("main");
  const q = selector => root.querySelector(selector);
  const click = selector => q(selector).click();
  const selected = selector => q(selector).getAttribute("aria-pressed")==="true";
  const esc = () => document.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape"}));
  const sends = [], cancels = [], actions = [];
  let finish, revision="a", topic="1", error=false, source="direct";
  const view = mountCard(root, async name=>{ actions.push(name); }, {
    async read(uuid) {
      if (error) throw Error("disconnected");
      return {uuid, revision, topic, source, truncated:false, allowChoices:true,
        messages:[{role:"assistant",status:"done",content:"选哪个？\nA. 橙色\nB. 绿色\nC. 蓝色"}]};
    },
    async prewarm(){ throw Error("unwanted prewarm"); },
    listen:()=>new Promise(resolve=>{finish=resolve;}),
    async cancel(ticket){cancels.push(ticket);},
    async reply(payload){sends.push(payload);},
  }, "data:image/gif;base64,R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=");
  const snapshot = {language:"zh-CN",theme:"dark",activeUuid:"1",sessions:["橘子","小芽"].map((name,i)=>({
    uuid:String(i+1), name, avatar:null, percent:42, value:"42%", offline:false, extra:false,
    observedAt:Date.now(), reset:"—", resetAt:null, node:"新加坡 02 " + "线路".repeat(31)
  }))};
  view.update(snapshot);
  await wait();
  const refresh = async () => {click(".refresh");await wait();};
  const begin = async (text="  给这个项目\n写一份简报。  ") => {
    click(".mic");
    check(selected(".mic") && q(".send-mode").hidden,"hide switch during capture");
    const cancelRect=q(".mic").getBoundingClientRect();
    finish(text);
    await wait();
    return cancelRect;
  };
  const pending = () => !q(".review").hidden;
  const hover = async () => {
    q(".node").dispatchEvent(new PointerEvent("pointerenter",{pointerType:"mouse"}));
    await wait(200);
    check(!q(".node .detail-tip").hidden,"long tooltip open");
  };
  check(root.classList.contains("compact") && !q(".send-mode").hidden && selected(".instant"),"compact instant default");
  click(".mic");
  await hover();
  esc();
  finish("取消，不能发");
  await wait();
  check(!sends.length && cancels.length===1 && !selected(".mic") && !actions.length,
    "Escape cancels speech even with a tooltip open");
  click(".confirm");
  check(selected(".confirm") && !selected(".instant") && !sends.length, "mode switch only");
  const mic=await begin();
  check(pending() && !sends.length && q(".recipient").textContent.includes("橘子"),"review before sending");
  check(q(".review-text").textContent==="给这个项目 写一份简报。","show exactly what will be sent");
  const cancel=q(".discard").getBoundingClientRect(), send=q(".send").getBoundingClientRect();
  check(cancel.left<=mic.left+1 && cancel.right>=mic.right-1 && send.right<=mic.left,"preserve the cancellation target");
  check(q(".choice").disabled && q(".mic").disabled && document.activeElement!==q(".send"),"pending guard");
  click(".choice");click(".mic");click(".instant");
  check(!sends.length && pending() && selected(".confirm"),"hidden controls do not fire");
  q(".send").focus();
  await hover();
  click(".send");
  check(pending() && !sends.length && q(".node .detail-tip").hidden,"cannot activate an obscured Send button");
  click(".discard");
  check(!pending() && !q(".review-text").textContent && !sends.length,"cancel clears transcript");
  await begin("保留草稿吗？");
  esc();
  check(!pending() && !actions.length && !sends.length,"Escape dismisses review without closing card");
  await begin("不能发给另一个 Muse");
  click("nav button"); await wait();
  click(".send");
  check(!pending() && !sends.length && selected(".confirm"),"switch clears transcript and retains preference");
  await begin("不能回旧消息");
  revision="b";await refresh();click(".send");
  check(!pending() && !sends.length,"changed revision");
  await begin("不同话题");topic="2";await refresh();
  check(!pending() && !sends.length,"changed topic");
  await begin("改为网页");source="web";await refresh();
  check(!pending() && !sends.length,"changed backend");
  await begin("读取失败");error=true;await refresh();
  check(!pending() && !sends.length,"failed read");
  error=false;await refresh();
  await begin("无操作");click(".hero");await wait();
  check(!pending() && !sends.length && actions.at(-1)==="open","open session discards review");
  await begin("关闭");click(".close");await wait();
  check(!pending() && !sends.length && actions.at(-1)==="hide","hide discards review");
  for(const text of [" ", "中".repeat(281)]) {
    await begin(text);
    check(!pending() && !sends.length,"reject unreviewable text");
  }
  const long="🌱".repeat(280);
  await begin(long);
  await refresh();
  check(pending() && q(".review-text").textContent===long && q(".review-body").scrollHeight>q(".review-body").clientHeight,"complete long transcript, same revision");
  click(".send");click(".send");await wait();
  check(!pending() && sends.length===1 && sends[0].uuid==="2" && sends[0].text===long &&
    sends[0].revision==="b" && sends[0].source==="web","exactly once, original session and revision");
  revision="c";await refresh();
  check(selected(".confirm"),"review still selected");
  const target=q(".choice:last-child");
  target.focus();await hover();target.click();
  check(sends.length===1 && q(".node .detail-tip").hidden,"covered choice blocked");
  target.click();await wait();
  check(!pending() && sends.length===2 && sends[1].text==="C. 蓝色","choices are always direct");
  revision="d";await refresh();
  click(".instant");
  await begin("立即发送");
  check(!pending() && sends.length===3 && sends[2].text==="立即发送","back to auto-send");
  return checks;
}

const [result] = await build({
  configFile:false,logLevel:"error",
  build:{write:false,lib:{entry:"src/museCard/view.ts",formats:["iife"],name:"Card"},
    rollupOptions:{output:{inlineDynamicImports:true}}},
});
const css = readFileSync(new URL("../src/museCard/style.css",import.meta.url),"utf8");
for (const [width,height] of [[344,164],[392,192]]) {
  const html = '<!doctype html><html lang="zh-CN"><meta charset="utf-8">' +
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; img-src data:; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'">' +
    '<style>'+css+'#card{width:'+width+'px;height:'+height+'px}</style><main id="card"></main><output></output><script>'+
    result.output[0].code + '\n(' + test.toString() + ')(Card).then(n=>document.querySelector("output").textContent="passed "+n,'+
    'e=>document.querySelector("output").textContent="failed "+e.message)</script></html>';
  await runCardFixture(`Muse card voice send mode ${width}×${height}`,html);
}
