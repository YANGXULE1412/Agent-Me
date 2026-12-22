import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { gunzipSync } from "node:zlib";

// Archive digests come from https://api.github.com/repos/MetaCubeX/mihomo/releases/tags/v1.19.35.
// Pin the extracted files too so cached sidecars are checked even on offline builds.
const VERSION = "1.19.35";
const MAC_ARM = "aarch64-apple-darwin";
const MAC_X64 = "x86_64-apple-darwin";
const WINDOWS = "x86_64-pc-windows-msvc";
const TARGETS = {
  [MAC_ARM]: {
    archive: `mihomo-darwin-arm64-v${VERSION}.gz`,
    archiveSha256: "82964a173f0c8741e22cf361dd9b78da1e8840c02ec0a1af6b5aa849a684aed7",
    binarySha256: "059cdc6ea7b10b4fdbf61be6541160a833a095f53ba1618aec3363a8c37c0f05",
  },
  // Use GOAMD64 v1 so the desktop app also works on CPUs without AVX2.
  [MAC_X64]: {
    archive: `mihomo-darwin-amd64-v1-v${VERSION}.gz`,
    archiveSha256: "567882f7d0d037947046a572c5c89e647f9e1fb4d66274f6ecb3d31e880acc4d",
    binarySha256: "4b60d500df44067371a76365a9d1538640274d8f39322b5d4a077604ea182aca",
  },
  [WINDOWS]: {
    archive: `mihomo-windows-amd64-v1-v${VERSION}.zip`,
    archiveSha256: "41c6bb95874d4975a4438e7afbebbb148cfc3167bf81d421a7243ceb9a338962",
    binarySha256: "91252a65f22b21fe9185872f38b58e793c994bd2a3749df2327612c827eef292",
  },
};
const binDir = fileURLToPath(new URL("../src-tauri/binaries/", import.meta.url));

function defaultHostTargets() {
  if (process.platform === "darwin") return [process.arch === "arm64" ? MAC_ARM : MAC_X64];
  if (process.platform === "win32") return [WINDOWS];
  return [];
}

function binaryPath(target) {
  return join(binDir, `mihomo-${target}${target === WINDOWS ? ".exe" : ""}`);
}

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

function isVerified(target) {
  const path = binaryPath(target);
  const stat = lstatSync(path, { throwIfNoEntry: false });
  if (!stat) return false;
  if (!stat.isFile()) throw new Error(`Expected a regular file: ${path}`);
  return sha256(readFileSync(path)) === TARGETS[target].binarySha256;
}

function extractWindowsBinary(archive, tmpDir) {
  const zip = join(tmpDir, "mihomo.zip");
  const exe = "mihomo-windows-amd64-v1.exe";
  writeFileSync(zip, archive);
  const options = { maxBuffer: 96 * 1024 * 1024 };
  return process.platform === "win32"
    ? execFileSync(join(process.env.SystemRoot, "System32", "tar.exe"), ["-xOf", zip, exe], options)
    : execFileSync("unzip", ["-p", zip, exe], options);
}

async function prepareBinary(target, tmpDir) {
  const dest = binaryPath(target);
  const spec = TARGETS[target];
  if (!isVerified(target)) {
    const url = `https://github.com/MetaCubeX/mihomo/releases/download/v${VERSION}/${spec.archive}`;
    console.log(`[mihomo] downloading ${url}`);
    const response = await fetch(url, { signal: AbortSignal.timeout(120_000) });
    if (!response.ok) throw new Error(`Failed to download ${url}: HTTP ${response.status}`);
    const archive = Buffer.from(await response.arrayBuffer());
    if (sha256(archive) !== spec.archiveSha256) throw new Error(`SHA-256 mismatch: ${spec.archive}`);
    const binary = target === WINDOWS ? extractWindowsBinary(archive, tmpDir) : gunzipSync(archive);
    if (sha256(binary) !== spec.binarySha256) throw new Error(`SHA-256 mismatch: ${dest}`);
    const staged = join(tmpDir, "mihomo");
    writeFileSync(staged, binary, { mode: 0o755 });
    renameSync(staged, dest);
  }
  if (target !== WINDOWS) chmodSync(dest, 0o755);
  console.log(`[mihomo] verified v${VERSION}: ${dest}`);
}

async function main() {
  const { values } = parseArgs({ options: { targets: { type: "string" } } });
  const targets = values.targets?.split(",").map((s) => s.trim()) ?? defaultHostTargets();
  for (const target of targets) {
    if (!Object.hasOwn(TARGETS, target)) throw new Error(`Unsupported mihomo target triple: ${target}`);
  }
  if (targets.length === 0) {
    console.log("[mihomo] no targets to fetch on this platform");
    return;
  }

  mkdirSync(binDir, { recursive: true });
  const tmpDir = mkdtempSync(join(binDir, ".tmp-mihomo-"));
  try {
    for (const target of new Set(targets)) await prepareBinary(target, tmpDir);
    const buildMac = process.platform === "darwin" && targets.some((t) => t !== WINDOWS);
    if (buildMac && isVerified(MAC_ARM) && isVerified(MAC_X64)) {
      const staged = join(tmpDir, "universal");
      const dest = binaryPath("universal-apple-darwin");
      execFileSync("lipo", ["-create", "-output", staged, binaryPath(MAC_ARM), binaryPath(MAC_X64)]);
      const archs = execFileSync("lipo", ["-archs", staged], { encoding: "utf8" }).trim().split(/\s+/);
      if (!archs.includes("arm64") || !archs.includes("x86_64")) {
        throw new Error(`Missing Mihomo universal architecture: ${archs.join(" ")}`);
      }
      chmodSync(staged, 0o755);
      renameSync(staged, dest);
      console.log(`[mihomo] universal: ${dest}`);
    }
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
