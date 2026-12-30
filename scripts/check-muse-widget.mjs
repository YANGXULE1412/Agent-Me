import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { accessSync, constants, existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

const run = (cmd, args, input) => execFileSync(cmd, args, { input, encoding: "utf8", stdio: "pipe" });
const plist = input => JSON.parse(run("plutil", ["-convert", "json", "-o", "-", "-"], input));
const info = bundle => plist(readFileSync(join(bundle, "Contents/Info.plist")));
const archs = binary => run("lipo", ["-archs", binary]).trim().split(/\s+/);
const required = ["arm64", "x86_64"];

function extensions(bundle) {
  const plugins = join(bundle, "Contents/PlugIns");
  return existsSync(plugins) ? readdirSync(plugins).filter(file => file.endsWith(".appex")) : [];
}

function checkNested(bundle, host, name, id, type) {
  const metadata = info(bundle);
  assert.equal(metadata.CFBundleIdentifier, id);
  assert.equal(metadata.CFBundleShortVersionString, host.CFBundleShortVersionString);
  assert.equal(metadata.CFBundleVersion, host.CFBundleVersion);
  assert.equal(metadata.CFBundleName, type === "APPL" ? "AgentMe Muse" : name);
  assert.equal(metadata.CFBundleDisplayName, "Muse · AgentMe");
  assert.equal(metadata.CFBundleExecutable, name);
  assert.equal(metadata.CFBundlePackageType, type);
  assert.equal(metadata.LSMinimumSystemVersion, "14.0");
  assert.equal(metadata.CFBundleURLTypes, undefined, `${name} must not register URL schemes`);
  const binary = join(bundle, "Contents/MacOS", name);
  accessSync(binary, constants.X_OK);
  assert.deepEqual(archs(binary).sort(), required, `${name} must be universal`);
  run("codesign", ["--verify", "--strict", "--deep", bundle]);
  return metadata;
}

function entitlements(bundle, arch) {
  const xml = run("codesign", ["-d", "--architecture", arch, "--entitlements", "-", "--xml", bundle]);
  return xml.trim() ? plist(xml) : {};
}

function check(app, universal) {
  const config = new URL("../src-tauri/tauri.conf.json", import.meta.url);
  const { identifier, version } = JSON.parse(readFileSync(config, "utf8"));
  const helper = join(app, "Contents/Helpers/AgentMe Muse.app");
  const helperId = `${identifier}.MuseWidgetHost`;
  const widget = join(helper, "Contents/PlugIns/MuseWidget.appex");
  const host = info(app);
  assert.equal(host.CFBundleIdentifier, identifier);
  assert.equal(host.CFBundleShortVersionString, version);
  assert.deepEqual(extensions(app), [], "Widget extension belongs inside AgentMe Muse.app only");
  assert.deepEqual(extensions(helper), ["MuseWidget.appex"], "Expected one widget in AgentMe Muse.app");
  const hostArchs = archs(join(app, "Contents/MacOS", host.CFBundleExecutable));
  assert(hostArchs.every(arch => required.includes(arch)), "Unsupported host architecture");
  if (universal) assert.deepEqual(hostArchs.sort(), required, "Host must be universal");
  const relay = checkNested(helper, host, "MuseWidgetHost", helperId, "APPL");
  assert.equal(relay.LSUIElement, true, "MuseWidgetHost must be a UI element agent");
  assert.equal(relay.CFBundleIconFile, "icon.icns");
  accessSync(join(helper, "Contents/Resources", relay.CFBundleIconFile), constants.R_OK);
  const extension = checkNested(widget, host, "MuseWidget", `${helperId}.MuseWidget`, "XPC!");
  assert.equal(extension.NSExtension?.NSExtensionPointIdentifier, "com.apple.widgetkit-extension");
  run("codesign", ["--verify", "--strict", "--deep", app]);
  for (const arch of required) {
    assert.deepEqual(entitlements(helper, arch), {}, `Unexpected MuseWidgetHost entitlements for ${arch}`);
    assert.deepEqual(entitlements(widget, arch), {
      "com.apple.security.app-sandbox": true,
      "com.apple.security.temporary-exception.files.home-relative-path.read-only": [
        `/Library/Caches/${identifier}.muse-widget/`,
      ],
    }, `Unexpected MuseWidget entitlements for ${arch}`);
  }
  console.log(`[MuseWidget] OK · ${version} · app ${hostArchs.join("+")} · helper and widget arm64+x86_64 · signatures and sandbox verified`);
}

try {
  const [path, flag] = process.argv.slice(2);
  if (!path || (flag && flag !== "--universal") || process.argv.length > 4) {
    throw new Error("Usage: node scripts/check-muse-widget.mjs /path/to/AgentMe.app [--universal]");
  }
  check(resolve(path), flag === "--universal");
} catch (error) {
  console.error(`[MuseWidget] ${error.message}`);
  process.exitCode = 1;
}
