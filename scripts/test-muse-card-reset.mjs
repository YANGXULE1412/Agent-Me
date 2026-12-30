import assert from "node:assert/strict";
import {build} from "vite";

const [bundle] = await build({
  configFile:false, logLevel:"error",
  build:{write:false, lib:{entry:"src/museCard/reset.ts",formats:["es"]}},
});
const {resetCountdown} = await import("data:text/javascript;base64," + Buffer.from(bundle.output[0].code).toString("base64"));
const hour = 3600000;
const minute = 60000;
const envTZ=process.env.TZ;
let checks=0;
const eq=(actual, expected, why)=>{
  assert.equal(actual,expected,why);
  checks++;
};
try {
  for (const zone of ["Asia/Shanghai","America/Los_Angeles","Pacific/Auckland"]) {
    process.env.TZ=zone;
    const ref = +new Date(2026,11,29,19,27);
    const due = +new Date(2026,11,31,8,0);
    const show = (reset,resetAt=null,now=ref,english=false) => resetCountdown({resetAt,observedAt:ref,reset},now,english);
    for (const text of [
      "12月31日 08:00","每周限额将在12月31日 08:00重置","週限額重設時間：12月 31日 08:00",
      "Weekly quota resets: Dec. 31, 2026 8:00 AM","Weekly limit resets on December 31 at 8:00 AM",
      "2026-12-31 08:00","2026/12/31 08:00","12/31 08:00","周四 08:00",
    ]) eq(show(text).text,"1D12H",text+" "+zone);
    eq(show("另一个日期",due).text,"1D12H","epoch wins");
    for (const [h, expected] of [[36.55,"<2D"],[24,"1D"],[23.99,"<24H"],[48,"2D"],[1,"1H"],[1.5,"<2H"],[0.2,"<1H"]]) {
      const value = show("",ref+h*hour);
      eq(value.brief ?? value.text,expected,"short format " + h);
    }
    eq(show("",due).next, due-36*hour+1,"next hour boundary");
    eq(show("",due,show("",due).next).text,"1D11H","ticking past a whole hour");
    eq(show("",due,due-24*hour).text,"1D0H","exactly a day");
    eq(show("",due,due-hour).text,"0D1H","exactly an hour");
    eq(show("",due,due-5*minute).text,"<1H","last minutes");
    eq(show("",due,due).text,"—","expired");
    eq(show("今天 09:00").text,"—","no rollover on stale clock");
    eq(show("明天 08:00").text,"0D12H","tomorrow");
    eq(show("明天 08:00",null,ref+11*hour).text,"0D1H","anchored to observation");
    eq(show("约 2天3小时后重置").text,"2D3H","relative days and hours");
    eq(show("约 12 小时30分后重置").text,"0D12H","relative minutes");
    eq(show("Resets in ~12h 30m").text,"0D12H","localized duration");
    eq(show("约 2 天后").text,"≈2D","rounded days lack hours");
    eq(show("约 30 分钟后").text,"<1H","short duration");
    eq(show("01月01日 08:00").text,"2D12H","new year");
    eq(show("Weekly limit resets on January 2, 2027").text,"4D","date without clock");
    eq(show("Weekly limit resets Dec 31").text,"2D","raw calendar days");
    eq(show("12月29日",null,ref,true).text,"Today","no invented hours");
    eq(show("12月31日 08:00",null,due+24*hour).text,"—","no one-year rollover after expiry");
    for (const text of ["12月30日 25:00","31月1日 09:00","2月31日 09:00","12/31 9:77","未知","—",""])
      eq(show(text).text,"—",text);
  }
  process.env.TZ="America/Los_Angeles";
  const dst = +new Date(2026,2,7,12);
  eq(resetCountdown({reset:"明天 12:00",observedAt:dst,resetAt:null},dst).text,"0D23H","DST clock");
  eq(resetCountdown({reset:"3月8日",observedAt:dst,resetAt:null},dst).text,"1D","DST calendar");
} finally {
  if (envTZ==null) delete process.env.TZ;
  else process.env.TZ=envTZ;
}
console.log("Muse reset countdown passed",checks,"checks in three time zones");
