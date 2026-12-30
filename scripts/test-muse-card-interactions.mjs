// Real card UI with local fixtures only. No Tauri, microphone or account access.
import { readFileSync } from "node:fs";
import { build } from "vite";
import { runCardFixture } from "./muse-card-browser.mjs";

async function test({ mountCard }, chatWidth) {
  let checks = 0;
  function expect(ok, reason) {
    if (!ok) throw new Error(reason);
    checks++;
  }
  const wait = (ms = 0) => new Promise(done => setTimeout(done, ms));
  function deferred() {
    let resolve, reject;
    const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
    return {promise, resolve, reject};
  }
  const root = document.querySelector("#card");
  const find = s => root.querySelector(s);
  const width = s => find(s).offsetWidth;
  const click = s => find(s).click();
  const choices = () => root.querySelectorAll(".choice").length;
  const main = () => find(".selected-name").textContent;
  const prompt = "你选哪个？\nA. 茶室\nB. 甜品店\nC. 咖啡馆";
  const turn = (content, status = "done") => ({role: "assistant", content, status});
  const data = (uuid, revision, messages, extra = {}) =>
    ({uuid, revision, messages, source: "direct", topic: "周末", truncated: false, ...extra});
  const profiles = ["小芽","橘子","阿蓝","桃桃","青团"].map((name,i)=>({
    name, uuid:String(i), percent:i*20, value:i*20+"%", extra:false, observedAt:Date.now(),
    resetAt:Date.now()+131580000, reset:"12月31日 08:00", node:"日本 · 东京 01", offline:false, avatar:null,
  }));
  const snapshot = {language:"zh-CN", theme:"light", activeUuid:"0", sessions:profiles};
  const sends = [], actions = [], cancelled = [], wakes = [];
  const initial = deferred();
  let record = deferred(), delivery = deferred(), recordingTicket;
  const rows = [initial.promise, data("1","b",[turn(prompt)]), data("2","c",[turn("阿蓝的回复")]),
    data("3",null,[],{source:"unloaded"}), data("4",null,[],{source:"unloaded"})];
  const view = mountCard(root, async (...args) => { actions.push(args); }, {
    read: async id => rows[+id],
    prewarm: async id => { wakes.push(id); },
    reply: async payload => { sends.push(payload); await delivery.promise; },
    listen: async ticket => { recordingTicket=ticket; return record.promise; },
    cancel: async ticket => { cancelled.push(ticket); },
  }, "data:image/gif;base64,R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=");
  view.update(snapshot);
  expect(find(".refresh").getAttribute("aria-busy")==="true", "initial history is pending");
  expect(width(".details") === 21 && getComputedStyle(find(".body")).gridTemplateColumns === "37px 21px"
    && width("nav") > width(".details") && width(".chat") === chatWidth, "compact layout and inset rail");
  const first = find("nav button");
  expect(first.title.includes("橘子") && first.getAttribute("aria-label").includes("20%"), "exact values on hover and for assistive technology");
  expect(!first.querySelector(".mini").textContent && first.querySelector(".mini i").style.width==="20%", "small portraits have just a quota bar");
  expect(find(".details").getAttribute("aria-label").includes("小芽"), "details belong to the main portrait");
  expect(find(".hero .face").offsetWidth > width("nav .face"), "large avatar");
  const sampleDetails = (changes, theme="light") => view.update({...snapshot,theme,
    sessions:[{...profiles[0],...changes},...profiles.slice(1)]});
  const visible = selector => find(selector).getClientRects().length > 0;
  const tipFor = row => find(row+" .detail-tip");
  const tipValue = row => tipFor(row).querySelector("b").textContent;
  const openTips = () => root.querySelectorAll(".detail-tip:not([hidden])").length;
  const point = (row,type) => find(row).dispatchEvent(new PointerEvent(type,{pointerType:"mouse"}));
  const detailBox = find(".details").getBoundingClientRect();
  const icons = [".gauge",".reset svg",".region-flag"].map(s => find(s).getBoundingClientRect());
  const centers = icons.map(r => r.top + r.height/2);
  expect(icons.every((r,i) => r.width===(i===2 ? 15 : 16) && r.height>=10 &&
    Math.abs(r.left+r.width/2-detailBox.left-detailBox.width/2)<.6)
    && Math.abs(centers[0]+centers[2]-2*centers[1])<1, "three centered and evenly spaced icons");
  expect(!find(".details").innerText.trim() && !visible(".globe") && !visible(".track i") && !openTips(),
    "compact rail shows icons only");
  const flag = find(".region-flag");
  await flag.decode();
  expect(flag.dataset.region==="JP" && flag.src.startsWith("data:image/svg+xml") && flag.naturalWidth>0,
    "the node flag decodes offline");

  // Crossing the strip should not cover a message. Pausing or focusing a row
  // should display the same complete information without moving the chat.
  point(".quota","pointerenter");
  point(".quota","pointerleave");
  await wait(210);
  expect(!openTips(),"a fleeting hover leaves no delayed hint");
  const rail = find("nav");
  const visiblePeers = () => {
    const box = rail.getBoundingClientRect();
    return [...rail.children].filter(button => {
      const r = button.getBoundingClientRect();
      return r.top>=box.top-.5 && r.bottom<=box.bottom+.5;
    });
  };
  const capacity = root.clientHeight===164 ? 3 : 4;
  expect(visiblePeers().length===capacity, "show three whole alternate sessions, four in a taller card");
  expect(visiblePeers().every(button => button.offsetHeight>=30 && button.offsetWidth>=30 &&
    button.querySelector(".mini").offsetWidth===20), "room for each portrait and its quota bar");
  rail.scrollTop = rail.scrollHeight;
  expect(visiblePeers().length===capacity && visiblePeers().at(-1)===rail.lastElementChild,
    "can scroll to the last session without losing a whole row");
  rail.scrollTop = 0;
  const exactReset = new Date(profiles[0].resetAt).toLocaleString("zh-CN",
    {year:"numeric",month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false});
  for (const [row,caption,value,extra=""] of [
    [".quota","剩余额度","0%"], [".reset","重置","1D12H",exactReset], [".node","节点","日本 · 东京 01"],
  ]) {
    const target = find(row), tip = tipFor(row);
    expect(target.tabIndex===0 && !target.hasAttribute("title") && target.getAttribute("aria-label")===
      [caption,value,extra].filter(Boolean).join(" · "), "full accessible description "+row);
    point(row,"pointerenter");
    expect(!openTips(), "hover waits before showing "+row);
    await wait(210);
    const box = tip.getBoundingClientRect(), card = root.getBoundingClientRect();
    expect(openTips()===1 && box.width>0 && box.left>=detailBox.right && box.right<=card.right &&
      box.top>=card.top && box.bottom<=card.bottom && width(".chat")===chatWidth, "hint fits beside "+row);
    expect(tip.querySelector("span").textContent===caption && tipValue(row)===value &&
      tip.querySelector("small").textContent===extra, "complete hover contents "+row);
    const hit = document.elementFromPoint(box.left+box.width/2,box.top+box.height/2);
    expect(tip.contains(hit), "hint intercepts clicks over chat "+row);
    hit.click();
    point(row,"pointerleave");
    expect(!openTips(), "leaving closes "+row);
    target.focus();
    expect(document.activeElement===target && openTips()===1 && !tip.hidden, "focus opens "+row);
    target.blur();
    expect(!openTips(), "blur closes "+row);
  }
  point(".quota","pointerdown");
  point(".node","pointerdown");
  expect(openTips()===1 && !tipFor(".node").hidden, "a press immediately replaces the previous hint");
  document.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape"}));
  expect(!openTips() && !actions.length && !sends.length && !recordingTicket && main()==="小芽",
    "Escape dismisses the hint only and inspecting it triggers no action");

  const arc = find(".gauge .remaining");
  for (const theme of ["light","dark"]) {
    for (const [percent,level,token] of [[0,"empty","scarce"],[9.5,"low","scarce"],[25,"low","scarce"],
      [25.1,"medium","half"],[50,"medium","half"],[50.1,"high","ample"],[100,"high","ample"]]) {
      sampleDetails({percent,value:percent+"%"},theme);
      const color = document.createElement("span").style;
      color.color = getComputedStyle(find(".details")).getPropertyValue("--"+token);
      expect(find(".quota").dataset.level===level && color.color && getComputedStyle(arc).stroke===color.color,
        theme+" quota color "+percent);
      expect(visible(".remaining") && arc.getAttribute("pathLength")==="100" &&
        arc.getAttribute("stroke-dasharray")===percent+" 100" && visible(".zero-mark")===(percent===0)
        && !visible(".infinity") && tipValue(".quota")===percent+"%", "arc and exact balance "+percent);
    }
  }
  sampleDetails({percent:null,value:"—",node:"跟随系统"});
  expect(visible(".rim") && !visible(".remaining") && !visible(".zero-mark") && !visible(".infinity") &&
    getComputedStyle(find(".rim")).strokeDasharray!=="none", "unknown is a dotted ring, not zero");
  expect(visible(".globe") && !visible(".region-flag") && !flag.hasAttribute("src") && !flag.dataset.region
    && tipValue(".node")==="跟随系统", "unknown route clears the previous flag");
  sampleDetails({percent:null,value:"∞",node:"🇸🇬 新加坡 · 02 · 容灾"});
  expect(visible(".infinity") && !visible(".rim") && !visible(".remaining") && tipValue(".quota")==="∞",
    "unlimited replaces the ring");
  expect(visible(".region-flag") && !visible(".globe") && flag.dataset.region==="SG" &&
    tipValue(".node")==="🇸🇬 新加坡 · 02 · 容灾", "keep the full route including failover");
  sampleDetails({percent:42,value:"42%",extra:true,observedAt:Date.now()-16*60000});
  find(".quota").focus();
  expect(visible(".remaining") && getComputedStyle(find(".rim")).strokeDasharray!=="none" &&
    tipFor(".quota").querySelector("small").textContent.startsWith("缓存 · ") &&
    find(".quota").getAttribute("aria-label").includes("额外剩余 · 42% · 缓存"), "cached extra quota has a timestamp");
  for (const value of ["99999","100,200","98,765,432"]) {
    sampleDetails({value,percent:null});
    expect(tipValue(".quota")===value && !tipFor(".quota").hidden && !tipFor(".quota").querySelector("small").textContent,
      "focused hint shows the full fresh balance "+value);
  }
  find(".reset").focus();
  for (const [reset,display] of [["约 12 小时 30 分后","12H"],["in ~12h 30m","12H"],["约 20 分钟后","<1H"]]) {
    sampleDetails({reset,resetAt:null});
    expect(tipValue(".reset")===display && tipFor(".reset").querySelector("small").textContent===reset,
      "full relative reset "+reset);
  }
  for (const [hours,display] of [[36.55,"1D12H"],[167.9,"6D23H"],[23.4,"23H"],[.5,"<1H"],[-1,"—"]]) {
    sampleDetails({resetAt:Date.now()+hours*3600000});
    expect(tipValue(".reset")===display, "countdown in the open hint "+display);
  }
  sampleDetails({resetAt:Date.now()+120});
  expect(tipValue(".reset")==="<1H","near expiry");
  await wait(200);
  expect(!tipFor(".reset").hidden && tipValue(".reset")==="—","open countdown expires without another snapshot");
  view.update(snapshot);
  find(".quota").focus();
  expect(!tipFor(".quota").hidden && tipValue(".quota")==="0%","previous account hint is open before switching");
  expect(find(".mic").disabled, "no dictation before a verified read");
  const choose = async (n=1) => { click("nav button:nth-child("+n+")"); await wait(); };
  await choose();
  expect(find(".refresh").getAttribute("aria-busy")==="false", "ready after switch");
  expect(main()==="橘子" && actions.length===0, "small avatar is local");
  expect(find(".details").getAttribute("aria-label").includes("橘子") && !openTips() &&
    tipValue(".quota")==="20%" && arc.getAttribute("stroke-dasharray")==="20 100",
    "switch dismisses the previous hint and updates the main quota");
  expect(first.title.includes("小芽") && first.querySelector(".mini i").style.width==="0%", "swapped portrait and its own bar");
  initial.resolve(data("0","a",[turn("stale first result")]));
  rows[0] = data("0","a",[turn("小芽的回复")]);
  await wait();
  expect(!root.textContent.includes("stale first") && choices()===3, "late history ignored");
  expect(find(".feed").scrollHeight<=find(".feed").clientHeight, "three short options fit");
  expect(find(".quick").getBoundingClientRect().bottom<=root.getBoundingClientRect().bottom+1,"voice visible");
  click(".hero");
  expect(actions[0].join() === "open,1", "large avatar enters selected session");
  click(".pin"); await wait();
  expect(find(".pin").getAttribute("aria-pressed") === "true","pin on");
  click(".pin"); await wait();
  expect(actions.at(-1)[0] === "unpin","pin off");
  const oldChoice = find(".choice");
  oldChoice.click(); oldChoice.click();
  expect(sends.length===1 && sends[0].text==="A. 茶室" && sends[0].uuid==="1" && sends[0].revision==="b","one tap is one reply");
  await choose();
  delivery.reject("uncertain");
  await wait();
  await choose();
  expect(choices()===0 && find(".mic").disabled && find(".voice-hint").textContent.includes("核对"),"unconfirmed send remains blocked after switching");
  const refresh = async value => { rows[1]=value; click(".refresh"); await wait(); };
  await refresh(data("1",null,[],{source:"offline"}));
  await refresh(data("1","b",[turn(prompt)]));
  expect(find(".mic").disabled, "missing version does not clear a pending send");
  await refresh(data("1","b2",[turn(prompt)]));
  expect(!find(".mic").disabled && choices()===3, "new question unlocks");
  delivery=deferred();
  click(".choice");
  await refresh(data("1","b3",[turn(prompt)]));
  delivery.resolve();
  await wait();
  expect(choices()===3 && !find(".mic").disabled, "new question arriving during send");
  click(".mic");
  expect(find(".voice-hint").textContent.includes("准备"), "wait for device before saying listening");
  view.listening("old");
  expect(find(".voice-hint").textContent.includes("准备"), "unrelated microphone event ignored");
  view.listening(recordingTicket);
  expect(find(".voice-hint").textContent.includes("正在听"), "microphone actually ready");
  await choose();
  view.listening(recordingTicket);
  expect(!find(".voice-hint").textContent.includes("正在听"), "late readiness ignored");
  record.resolve("不该发送");
  await wait();
  expect(sends.length===2 && cancelled.length===1, "switch cancels recording");
  await choose();
  record=deferred(); click(".mic");
  await refresh(data("1","b4",[turn("更新的话题")]));
  record.resolve("迟到的终稿"); await wait();
  expect(sends.length===2 && cancelled.length===2,"topic change cancels recording");
  record=deferred(); click(".mic"); click(".mic"); record.resolve("手动取消"); await wait();
  expect(sends.length===2 && cancelled.length===3, "second click cancels");
  record=deferred(); click(".mic"); document.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape"}));
  record.resolve("取消"); await wait();
  expect(sends.length===2 && actions.at(-1)[0] !== "hide", "escape cancels before hiding");
  record=deferred(); click(".mic"); record.reject("denied"); await wait();
  expect(sends.length===2 && find(".feedback").textContent.includes("麦克风"),"denied microphone");
  record=deferred(); click(".mic"); record.resolve(" "); await wait();
  record=deferred(); click(".mic"); record.resolve("哈".repeat(281)); await wait();
  expect(sends.length===2, "no empty or long transcript");
  record=deferred(); click(".mic"); record.resolve("  做一份\n简报  "); await wait();
  expect(sends.length===3 && sends[2].uuid==="1" && sends[2].text==="做一份 简报", "automatic text send");
  for (const status of ["error","needs_auth","waiting_approval","streaming","sending","queued"]) {
    await refresh(data("1",status==="error"?"error":null,[turn(prompt,status)]));
    expect(!choices(), "no options on "+status);
    if (status!=="error") expect(find(".mic").disabled,"no recording on "+status);
  }
  for (const content of ["执行这两步\n1. 整理\n2. 发送","请选择授权选项\nA. 允许\nB. 拒绝",
    "你想要哪个？\n1. 甲\n3. 丙","你想要哪个？\nA. 甲\nB. 甲","你想要哪个？\nA. 甲\nB. https://example.invalid"]) {
    await refresh(data("1","clean",[turn(content)]));
    expect(choices()===0, "unsafe or ambiguous list");
  }
  await refresh(data("1","web",[turn(prompt)],{source:"web",allowChoices:false}));
  expect(!choices(),"no guessing a redacted web prompt");
  await refresh(data("1","web2",[turn(prompt)],{source:"web",allowChoices:true}));
  expect(choices()===3,"complete web prompt");
  await refresh(data("1","long",[turn('<button id="injected">test</button>'+"消息".repeat(100))]));
  expect(!find("#injected") && find(".feed").scrollTop===0 && find(".feed").scrollHeight>find(".feed").clientHeight,"safe scrollable long message");
  await choose(3); await choose(4);
  await wait(470);
  expect(wakes.join()==="4","only the settled selection wakes");
  view.update({...snapshot,theme:"dark"}); await wait(420);
  expect(wakes.length===1 && main()==="青团", "metadata update does not wake or reset selection");
  await choose(3);
  expect(main()==="橘子" && !find(".mic").disabled,"return to the loaded test conversation");
  record=deferred(); click(".mic"); click(".close"); record.resolve("closed"); await wait();
  expect(actions.at(-1)[0]==="hide" && sends.length===3, "close cancels speech");

  // Long messages are the normal case. Inspect actual rendered lines and
  // hit targets instead of relying on a fixed character count for layout.
  const feed = find(".feed"), nav = find(".read-nav"), locator = find(".read-jump");
  const scroll = y => { feed.scrollTop = y; feed.dispatchEvent(new Event("scroll")); };
  const fullyVisible = b => {
    const r = b.getBoundingClientRect(), f = feed.getBoundingClientRect();
    return r.top >= f.top - .51 && r.bottom <= f.bottom + .51 && r.left >= f.left && r.right <= f.right;
  };
  const buttons = () => [...root.querySelectorAll(".choice")];
  const labels = ["先拍窗边自然光的生活照，把面料的纹理和上身效果都展示出来",
    "用纯色背景拍正面和侧面，再补一张领口的细节特写", "两套各拍一张，做小范围测试后再选主图"];
  const context = "光线从窗户左边照过来，产品右侧可以放一张白卡补光。".repeat(110);
  const survey = (body, list) => body + "\n\n你想先用哪套方案？\n" +
    list.map((s,i) => "**" + "ABCDEF"[i] + ".** " + s).join("\n");
  const long = survey(context,labels);
  await refresh(data("1","long-a",[turn(long)]));
  expect(long.length>2400 && choices()===3 && !nav.hidden && locator.textContent.includes("3"),"show shortcut for long unanswered question");
  expect(feed.scrollTop===0 && feed.scrollWidth===feed.clientWidth && !buttons().some(fullyVisible),"start at body, no hidden horizontal content");
  expect(find(".paragraph").textContent===context,"long introductory paragraph remains intact");
  scroll(76);
  locator.click();
  expect(buttons().every(fullyVisible),"three double-line options fit at once");
  expect(buttons().every((b,i)=>b.querySelector(".choice-text").textContent===labels[i] && b.scrollHeight===b.clientHeight),"unabridged answers");
  expect(sends.length===3 && locator.textContent.includes("正文"),"jump never submits");
  locator.click();
  expect(feed.scrollTop===76, "return to the exact line");
  locator.click();
  const firstOption = find(".choice");
  firstOption.focus();
  feed.scrollTop=76;
  firstOption.click();
  expect(sends.length===3,"offscreen option cannot send before the scroll event");
  feed.dispatchEvent(new Event("scroll"));
  expect(document.activeElement!==firstOption,"scrolling back to text clears a hidden reply target");
  await refresh(data("1","long-b",[turn(long)]));
  expect(feed.scrollTop===76, "same question with renewed revision preserves reading");
  await refresh(data("1",null,[{...turn(context,"streaming"),id:"response"}]));
  scroll(115);
  await refresh(data("1","stream-done",[{...turn(long),id:"response"}]));
  expect(feed.scrollTop===115 && choices()===3, "finished stream does not interrupt reading");
  await refresh(data("1","other-topic",[{...turn(long),id:"response"}],{topicId:"other"}));
  expect(feed.scrollTop===0,"new topic resets even when the text matches");
  const web = {source:"web",allowChoices:true,truncated:true};
  await refresh(data("1","web-long",[turn(long)],web));
  scroll(85);
  await refresh(data("1",null,[turn(long)],{...web,allowChoices:false}));
  expect(feed.scrollTop===85 && !choices(),"web draft disables answers without resetting the reader");
  await refresh(data("1","web-again",[turn(long)],web));
  expect(feed.scrollTop===85 && choices()===3,"older rows omitted still allows a verified latest question");
  const crowded = survey(context,labels.concat(labels.map(v=>"明天再"+v)));
  await refresh(data("1","multi",[turn(crowded)]));
  locator.click();
  const seen = new Set();
  for (let page=0;page<7;page++) {
    for (const b of buttons()) if (fullyVisible(b)) seen.add(b.textContent);
    if (find(".read-more").hidden) break;
    const y=feed.scrollTop;
    click(".read-more");
    expect(feed.scrollTop>y,"advance to the next complete row");
  }
  expect(seen.size===6 && find(".read-more").hidden && sends.length===3,"all six choices reachable without sending");
  for (const unsafe of ["审批请求\n"+long,"~~~\n"+long,"请访问 https://example.invalid\n"+long,
    survey(context,["甲".repeat(121),"短选项","另一个选项"]), "文".repeat(16000)+prompt,
    context+"\n你选哪张床？\n1.5 米双人床\n2.0 米大床",context+"\n你选哪个？\n1．５ 米\n2．０ 米",
    context+"\n你选哪个时间？\n1:30 出发\n2:30 出发"]) {
    await refresh(data("1","unsafe-long",[turn(unsafe)]));
    expect(!choices(),"never infer actions from a partial or untrusted long prompt");
  }
  await refresh(data("1","numbered",[turn(context+"\n你选哪张床？\n1. 1.5 米双人床\n2、2.0 米大床")]));
  expect(choices()===2 && find(".choice-text").textContent==="1.5 米双人床","unambiguous numbering preserves measurements");
  await refresh(data("1","article",[turn("无选项的说明文字。".repeat(38))]));
  expect(!nav.hidden && locator.textContent==="看下文","plain long message has a reading control");
  for (let step=0;step<12 && locator.textContent==="看下文";step++) locator.click();
  expect(feed.scrollTop+feed.clientHeight>=feed.scrollHeight-1,"can reach last line");
  locator.click();
  expect(feed.scrollTop===0 && sends.length===3,"return to article start");
  await refresh(data("1","short",[turn(prompt)]));
  expect(nav.hidden && choices()===3 && buttons().every(fullyVisible),"no extra navigation for a short reply");
  const wide = "🌿".repeat(120);
  await refresh(data("1","wide",[turn(survey(context,[wide,"重新确认构图"]))]));
  const stale = find(".choice");
  expect(choices()===2 && feed.scrollWidth===feed.clientWidth,"120 Unicode code points, no horizontal overflow");
  await refresh(data("1","wide-2",[turn(survey(context,[wide,"重新确认构图"]))]));
  stale.click();
  expect(sends.length===3,"old DOM cannot submit after refresh");
  locator.click();
  click(".choice"); await wait();
  expect(sends.length===4 && sends.at(-1).text==="A. "+wide && sends.at(-1).revision==="wide-2","one full reply on the current version");
  view.update({...snapshot,sessions:[]});
  expect(!find(".empty").hidden && !feed.textContent.includes("🌿") && nav.hidden, "removal clears previous text and navigation");
  return checks;
}

const [result] = await build({
  configFile:false, logLevel:"error",
  build:{write:false,lib:{entry:"src/museCard/view.ts",formats:["iife"],name:"Card"},
    rollupOptions:{output:{inlineDynamicImports:true}}},
});
const css = readFileSync(new URL("../src/museCard/style.css",import.meta.url),"utf8");
for (const [width,height] of [[344,164], [392,192]]) {
  const html = '<!doctype html><html lang="zh-CN"><meta charset="utf-8">' +
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; img-src data:; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'">' +
    '<style>'+css+'#card{width:'+width+'px;height:'+height+'px}</style><main id="card"></main><output></output><script>'+
    result.output[0].code + '\n(' + test.toString() + ')(Card,'+(width-58)+').then(n=>document.querySelector("output").textContent="passed "+n,'+
    'e=>document.querySelector("output").textContent="failed "+e.message)</script></html>';
  await runCardFixture(`Muse card interactions ${width}×${height}`, html);
}
