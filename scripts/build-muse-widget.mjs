import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../src-tauri/", import.meta.url));
const { identifier, version } = JSON.parse(readFileSync(join(root, "tauri.conf.json"), "utf8"));
const helperId = `${identifier}.MuseWidgetHost`;
// The source of bundle.macOS.files is relative to src-tauri, even with an external Cargo target dir.
const output = join(root, "target/widget");
mkdirSync(output, { recursive: true });
const temp = mkdtempSync(join(output, ".build-"));
const helper = join(temp, "MuseWidgetHost.app");
const widget = join(helper, "Contents/PlugIns/MuseWidget.appex");
const entitlements = join(temp, "MuseWidget.entitlements");

function writePlist(path, data) {
  execFileSync("plutil", ["-convert", "xml1", "-o", path, "-"], { input: JSON.stringify(data) });
}

// The release job merges only the outer app's executables. Both nested bundles need both slices.
function build(bundle, name, files, metadata) {
  const contents = join(bundle, "Contents");
  const sources = files.map(file => join(root, "native/muse-widget", file));
  const extension = Boolean(metadata.NSExtension);
  mkdirSync(join(contents, "MacOS"), { recursive: true });
  writePlist(join(contents, "Info.plist"), {
    CFBundleDevelopmentRegion: "en",
    CFBundleDisplayName: "Muse · AgentMe",
    CFBundleExecutable: name,
    CFBundleInfoDictionaryVersion: "6.0",
    CFBundleName: name,
    CFBundleShortVersionString: version,
    CFBundleVersion: version,
    CFBundleSupportedPlatforms: ["MacOSX"],
    LSMinimumSystemVersion: "14.0",
    ...metadata,
  });

  const slices = ["arm64", "x86_64"].map(arch => {
    const slice = join(temp, `${name}-${arch}`);
    execFileSync("xcrun", [
      "--sdk", "macosx", "swiftc", "-target", `${arch}-apple-macosx14.0`, "-O",
      "-swift-version", "5", "-parse-as-library", "-module-name", name,
      ...(extension ? ["-application-extension", "-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"] : []),
      ...sources, "-o", slice,
    ], { stdio: "inherit" });
    return slice;
  });
  execFileSync("lipo", ["-create", ...slices, "-output", join(contents, "MacOS", name)]);
  execFileSync("codesign", [
    "--force", "--sign", process.env.APPLE_SIGNING_IDENTITY || "-", "--options", "runtime",
    ...(extension ? ["--entitlements", entitlements] : []), bundle,
  ]);
  execFileSync("codesign", ["--verify", "--strict", "--deep", bundle]);
}

try {
  writePlist(entitlements, {
    "com.apple.security.app-sandbox": true,
    "com.apple.security.temporary-exception.files.home-relative-path.read-only": [
      `/Library/Caches/${identifier}.muse-widget/`,
    ],
  });
  build(widget, "MuseWidget", ["Widget.swift", "Presentation.swift"], {
    CFBundleIdentifier: `${helperId}.MuseWidget`,
    CFBundlePackageType: "XPC!",
    NSExtension: { NSExtensionPointIdentifier: "com.apple.widgetkit-extension" },
  });
  const resources = join(helper, "Contents/Resources");
  mkdirSync(resources, { recursive: true });
  copyFileSync(join(root, "icons/icon.icns"), join(resources, "icon.icns"));
  build(helper, "MuseWidgetHost", ["Relay.swift"], {
    CFBundleIdentifier: helperId,
    CFBundleName: "AgentMe Muse",
    CFBundlePackageType: "APPL",
    CFBundleIconFile: "icon.icns",
    LSUIElement: true,
  });
  const destination = join(output, "MuseWidgetHost.app");
  rmSync(destination, { recursive: true, force: true });
  renameSync(helper, destination);
  console.log(`[MuseWidget] ${destination} (arm64, x86_64)`);
} finally {
  rmSync(temp, { recursive: true, force: true });
}
