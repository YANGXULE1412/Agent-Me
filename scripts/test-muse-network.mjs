// Exercise account selection and album actions without a profile or a native device.
import assert from "node:assert/strict";
import { build } from "vite";

async function load(entry) {
  const [bundle] = await build({
    configFile: false, logLevel: "error",
    build: { write: false, lib: { entry, formats: ["es"] },
      rollupOptions: { external: [/^pdfjs-dist\//], output: { inlineDynamicImports: true } } },
  });
  return import(`data:text/javascript;base64,${Buffer.from(bundle.output[0].code).toString("base64")}`);
}
globalThis.document = { documentElement: {} };
const { renderMuseNetwork, networkAccounts } = await load("src/views/museNetwork.ts");
const a = { uuid: "aaaaaa-1", providerId: "muse", authState: "authenticated", alias: "<User>" };
const b = { ...a, uuid: "bbbbbb-2" };
const state = { accounts: [a, b, { ...a, providerId: "hark" }, { ...b, authState: "pending" }] };
assert.deepEqual(networkAccounts(state), [a, b]);
const expired = { ...b, cookieExpiresAtMs: Date.now() - 1000 };
const valid = { ...a, cookieExpiresAtMs: Date.now() + 60_000 };
const cleaning = { accounts: [a, b], pendingCleanup: [
  { providerId: "muse", uuid: b.uuid }, { providerId: "hark", uuid: a.uuid },
] };
assert.deepEqual(networkAccounts({ accounts: [valid, expired] }), [valid]);
assert.deepEqual(networkAccounts(cleaning), [a]);
assert.equal(networkAccounts({ accounts: [{ ...a, cookieExpiresAtMs: 0 }] }).length, 1);
const render = (current, saving = false) => renderMuseNetwork(current,
  { kind: "muse-network", uuid: b.uuid, saving, link: '" /><a href="#">' }, "modal");
const html = render(state);
assert.match(html, /&lt;User&gt; #aaaaaa/);
assert.match(html, /value="bbbbbb-2" selected>&lt;User&gt; #bbbbbb/);
assert.doesNotMatch(html, /<User>|<a href=/);
assert.doesNotMatch(html, /id="network-open"[^>]*disabled/);
for (const inactive of [render(state, true), render({ accounts: [a] }), render({ accounts: [] }),
  render({ accounts: [a, expired] }), render(cleaning)]) {
  assert.match(inactive, /id="network-open"[^>]*disabled/);
  assert.doesNotMatch(inactive, /value="aaaaaa-1" selected/);
}

const { renderMessageMediaHtml } = await load("src/utils/media.ts");
const card = (kind, mobile = true, localPath = "synthetic", name = "sample") =>
  renderMessageMediaHtml([{ kind, localPath, name, url: "" }], mobile);
for (const kind of ["image", "video"]) {
  assert.match(card(kind), /data-media-preview-btn/);
  assert.match(card(kind), new RegExp('data-media-save-cache="synthetic"[^>]*data-media-kind="' + kind + '"'));
  assert.match(card(kind), /保存到相册|Save to Photos/);
  assert.doesNotMatch(card(kind, false), /保存到相册|Save to Photos/);
  assert.doesNotMatch(card(kind, true, null), /data-media-save-cache/);
}
for (const kind of ["audio", "file", "document"]) {
  assert.doesNotMatch(card(kind), /data-media-save-cache/);
  assert.match(card(kind, false), /data-media-save-cache/);
}
for (const name of ["example.xlsx", "example.DOCX", "example.pdf"]) {
  assert.match(card("document", true, "synthetic", name), /data-media-preview-btn/);
}
assert.doesNotMatch(card("document", true, null, "example.docx"), /data-media-preview-btn/);
console.log("Muse Network selection and mobile media actions passed");
