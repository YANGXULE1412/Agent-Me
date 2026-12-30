import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { pathToFileURL } from "node:url";

// Keep all card fixtures offline and isolated from the user’s browser profile.
export async function runCardFixture(label, html) {
  const chrome = process.env.CHROME_BIN || (process.platform === "darwin"
    ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" : "chromium");
  const profile = mkdtempSync(join(tmpdir(), "agentme-muse-card-web-"));
  try {
    const file = join(profile, "fixture.html");
    writeFileSync(file, html);
    const browser = spawn(chrome, [
      "--headless=new", "--disable-gpu", "--no-first-run", "--disable-sync", "--disable-extensions", "--disable-component-update",
      "--disable-background-networking", "--no-default-browser-check", "--host-resolver-rules=MAP * ~NOTFOUND",
      "--user-data-dir=" + profile, "--virtual-time-budget=3500", "--dump-dom", pathToFileURL(file).href,
    ], { stdio: ["ignore", "pipe", "ignore"], timeout: 20000, detached: process.platform !== "win32" });
    // Some headless macOS builds leave helper pipes open after dumping the page.
    // Only a complete output element produced by the fixture counts as a result.
    let htmlDump = "";
    browser.stdout.setEncoding("utf8").on("data", chunk => {
      htmlDump += chunk;
      if (htmlDump.includes("</output>")) browser.stdout.destroy();
    });
    await once(browser, "exit");
    if (process.platform !== "win32") {
      try { process.kill(-browser.pid, "SIGTERM"); } catch (error) { if (error.code !== "ESRCH") throw error; }
    }
    const status = htmlDump.match(/<output>(.*?)<\/output>/s)?.[1] || "fixture did not execute";
    assert.match(status, /^passed \d+$/);
    console.log(label, status, "checks");
  } finally {
    rmSync(profile, { recursive: true, force: true, maxRetries: 3 });
  }
}
