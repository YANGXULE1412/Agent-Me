import { chmodSync, existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";

const XRAY_VERSION = "26.11.9";
const TARGET_ASSETS = {
  "aarch64-apple-darwin": {
    archive: "Xray-macos-arm64-v8a.zip",
    binName: "xray",
    outName: "xray-aarch64-apple-darwin",
  },
  "x86_64-apple-darwin": {
    archive: "Xray-macos-64.zip",
    binName: "xray",
    outName: "xray-x86_64-apple-darwin",
  },
  "x86_64-pc-windows-msvc": {
    archive: "Xray-windows-64.zip",
    binName: "xray.exe",
    outName: "xray-x86_64-pc-windows-msvc.exe",
  },
};

function defaultHostTargets() {
  if (process.platform === "darwin") {
    return process.arch === "arm64" ? ["aarch64-apple-darwin"] : ["x86_64-apple-darwin"];
  }
  if (process.platform === "win32") {
    return ["x86_64-pc-windows-msvc"];
  }
  return [];
}

function parseTargetsArg(argv) {
  const idx = argv.indexOf("--targets");
  if (idx >= 0 && argv[idx + 1]) {
    return argv[idx + 1]
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
  }
  return defaultHostTargets();
}

async function fetchBinaryForTarget(target, binDir) {
  const spec = TARGET_ASSETS[target];
  if (!spec) {
    throw new Error(`Unsupported xray target triple: ${target}`);
  }
  const destPath = join(binDir, spec.outName);
  if (existsSync(destPath) && statSync(destPath).size > 1024 * 1024) {
    console.log(`[xray] already present: ${destPath}`);
    return;
  }

  const url = `https://github.com/XTLS/Xray-core/releases/download/v${XRAY_VERSION}/${spec.archive}`;
  console.log(`[xray] downloading ${url}`);
  const resp = await fetch(url, { redirect: "follow" });
  if (!resp.ok) {
    throw new Error(`Failed to download ${url}: HTTP ${resp.status}`);
  }
  const bytes = Buffer.from(await resp.arrayBuffer());
  const tmpDir = join(binDir, `.tmp-xray-${target}`);
  rmSync(tmpDir, { recursive: true, force: true });
  mkdirSync(tmpDir, { recursive: true });

  const archivePath = join(tmpDir, spec.archive);
  const { writeFileSync, copyFileSync } = await import("node:fs");
  writeFileSync(archivePath, bytes);

  try {
    if (process.platform === "win32") {
      try {
        execFileSync("tar", ["-xf", archivePath, "-C", tmpDir], { stdio: "inherit" });
      } catch {
        execFileSync(
          "powershell",
          [
            "-NoProfile",
            "-Command",
            `Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::ExtractToDirectory('${archivePath.replaceAll("'", "''")}', '${tmpDir.replaceAll("'", "''")}')`,
          ],
          { stdio: "inherit" }
        );
      }
    } else {
      execFileSync("unzip", ["-oq", archivePath, "-d", tmpDir], { stdio: "inherit" });
    }
    const extracted = join(tmpDir, spec.binName);
    if (!existsSync(extracted)) {
      throw new Error(`Expected binary not found in archive: ${extracted}`);
    }
    copyFileSync(extracted, destPath);
    if (!spec.outName.endsWith(".exe")) {
      chmodSync(destPath, 0o755);
    }
    console.log(`[xray] ready: ${destPath}`);
  } finally {
    rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function main() {
  const targets = parseTargetsArg(process.argv.slice(2));
  if (targets.length === 0) {
    console.log("[xray] no targets to fetch on this platform");
    return;
  }
  const binDir = resolve(process.cwd(), "src-tauri", "binaries");
  mkdirSync(binDir, { recursive: true });
  for (const target of targets) {
    await fetchBinaryForTarget(target, binDir);
  }
  if (process.platform === "darwin") {
    const arm64Bin = join(binDir, "xray-aarch64-apple-darwin");
    const x64Bin = join(binDir, "xray-x86_64-apple-darwin");
    const universalBin = join(binDir, "xray-universal-apple-darwin");
    if (existsSync(arm64Bin) && existsSync(x64Bin)) {
      execFileSync("lipo", ["-create", "-output", universalBin, arm64Bin, x64Bin], {
        stdio: "inherit",
      });
      chmodSync(universalBin, 0o755);
      console.log(`[xray] ready: ${universalBin}`);
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
