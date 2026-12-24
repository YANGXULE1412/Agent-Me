// Uses the installed Chrome/Chromium only. No user profile, web apps or external documents.
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateRawSync } from "node:zlib";
import { build } from "vite";

function archive(entries, compressed = true) {
  const files = [], index = [];
  let offset = 0;
  for (const [path, xml] of Object.entries(entries)) {
    const name = Buffer.from(path), text = Buffer.from(xml);
    const payload = compressed ? deflateRawSync(text) : text;
    const header = Buffer.alloc(30);
    header.writeUInt32LE(0x04034b50);
    header.writeUInt16LE(20, 4);
    header.writeUInt16LE(compressed ? 8 : 0, 8);
    header.writeUInt32LE(crc32(text), 14);
    header.writeUInt32LE(payload.length, 18);
    header.writeUInt32LE(text.length, 22);
    header.writeUInt16LE(name.length, 26);
    files.push(header, name, payload);
    const record = Buffer.alloc(46);
    record.writeUInt32LE(0x02014b50);
    header.copy(record, 6, 4);
    record.writeUInt32LE(offset, 42);
    index.push(record, name);
    offset += header.length + name.length + payload.length;
  }
  const directory = Buffer.concat(index), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(files.length / 3, 8);
  end.writeUInt16LE(files.length / 3, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...files, directory, end]);
}

function pdf(text) {
  const commands = text ? "BT /F1 12 Tf 10 110 Td (Sample document) Tj ET" : "0 0 10 10 re f";
  let doc = "%PDF-1.4\n";
  const positions = [];
  for (const block of [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    "<< /Length " + commands.length + " >>\nstream\n" + commands + "\nendstream",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ]) {
    positions.push(doc.length);
    doc += positions.length + " 0 obj\n" + block + "\nendobj\n";
  }
  const start = doc.length;
  doc += "xref\n0 6\n0000000000 65535 f \n";
  for (const pos of positions) doc += String(pos).padStart(10, "0") + " 00000 n \n";
  return Buffer.from(doc + "trailer\n<< /Root 1 0 R /Size 6 >>\nstartxref\n" + start + "\n%%EOF");
}

const word = body => '<w:document xmlns:w="urn:word"><w:body><w:p>' + body + '</w:p></w:body></w:document>';
const xlsx = {
  "xl/workbook.xml": '<workbook xmlns:r="urn:rel"><sheets><sheet name="价格" r:id="a"/><sheet name="归档" r:id="b" state="hidden"/><sheet name="合计" r:id="c"/></sheets></workbook>',
  "xl/_rels/workbook.xml.rels": '<Relationships><Relationship Id="a" Target="worksheets/sheet1.xml"/><Relationship Id="c" Target="/xl/worksheets/sheet3.xml"/></Relationships>',
  "xl/sharedStrings.xml": '<sst><si><t>产品</t></si></sst>',
  "xl/worksheets/sheet1.xml": '<worksheet><cols><col min="2" max="2" hidden="1"/></cols><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1"><v>123</v></c></row><row hidden="true"><c><v>456</v></c></row></sheetData></worksheet>',
  "xl/worksheets/sheet3.xml": '<worksheet><sheetData><row><c r="A2" t="inlineStr"><is><t>数字</t></is></c><c r="B2"><f>SUM(A1:A2)</f><v>42</v></c></row></sheetData></worksheet>',
  "xl/charts/chart1.xml": "<chart>unwanted</chart>",
};
const samples = {
  "body.docx": archive({ "word/document.xml": word("<w:r><w:t>正文</w:t></w:r><w:r><w:vanish/><w:t>隐藏</w:t></w:r><w:del><w:t>删除</w:t></w:del>") }),
  "bad.docx": archive({ "word/document.xml": "<notClosed>" }),
  "external.docx": archive({ "word/document.xml": '<!DOCTYPE r [<!ENTITY x "fake">]>' + word("<w:t>&x;</w:t>") }),
  "large.docx": archive({ "word/document.xml": word("<w:t>" + "a".repeat(200001) + "</w:t>") }),
  "path.docx": archive({ "../file": "ignored", "word/document.xml": word("<w:t>x</w:t>") }),
  "sheets.xlsx": archive(xlsx, false),
  "broken.xlsx": archive(xlsx).subarray(0, 120),
  "test.pdf": pdf(true),
  "no-text.pdf": pdf(false),
};
const buildResult = await build({
  configFile: false, logLevel: "error",
  build: { target: "esnext", write: false, rollupOptions: {
    input: "src/utils/documentPreview.ts", preserveEntrySignatures: "strict",
  } },
});
const assets = new Map(buildResult.output.map(asset => ["/" + asset.fileName, asset.code ?? asset.source]));
const entry = buildResult.output.find(asset => asset.isEntry).fileName;
async function verify(url, samples) {
  const { previewDocument } = await import(url);
  let count = 0;
  for (const [name, payload] of Object.entries(samples)) {
    const file = new File([Uint8Array.from(atob(payload), c => c.charCodeAt(0))], name);
    const expected = { "body.docx": "正文", "sheets.xlsx": "[价格]\nA1 产品\t\n\n[合计]\nA2 数字\tB2 42", "test.pdf": "Sample document" }[name];
    let result;
    try {
      result = await previewDocument(file);
    } catch (error) {
      if (expected || (name === "no-text.pdf" && !String(error).includes("扫描件"))
        || (name === "large.docx" && !String(error).includes("20 万字"))) throw new Error(name + ": " + error);
      count++;
      continue;
    }
    if (!expected || result.text !== expected || !result.warnings.length) throw new Error("Unexpected preview of " + name);
    count++;
  }
  return count;
}
const fixtures = Object.fromEntries(Object.entries(samples).map(([name, file]) => [name, file.toString("base64")]));
const page = '<!doctype html><body><script type="module">(' + verify.toString() + ')("/' + entry + '",' +
  JSON.stringify(fixtures) + ').then(n=>report("ok "+n),e=>report("fail "+e.message));' +
  'function report(result){fetch("/result",{method:"POST",body:result})}</script>';
let finish;
const done = new Promise(resolve => { finish = resolve; });
const server = createServer((req, res) => {
  if (req.url === "/result" && req.method === "POST") {
    let result = "";
    req.on("data", chunk => { result += chunk; });
    req.on("end", () => { res.end(); finish(result); });
  } else if (req.url === "/") {
    res.writeHead(200, { "Content-Type": "text/html;charset=utf-8", "Content-Security-Policy": "default-src 'self'; script-src 'self' 'unsafe-inline'; worker-src 'self' blob:" });
    res.end(page);
  } else if (assets.has(req.url)) {
    res.writeHead(200, { "Content-Type": "text/javascript" });
    res.end(assets.get(req.url));
  } else res.writeHead(404).end();
});
await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
const chrome = process.env.CHROME_BIN || (process.platform === "darwin" ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" : "chromium");
const browser = spawn(chrome, [
  "--headless=new", "--no-first-run", "--disable-sync", "--disable-extensions", "--disable-component-update",
  "--disable-background-networking", "--no-default-browser-check", "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
  "--user-data-dir=" + mkdtempSync(join(tmpdir(), "agentme-docs-")), "http://127.0.0.1:" + server.address().port,
], { stdio: "ignore" });
browser.on("error", error => finish(error.message));
browser.on("exit", () => finish("Browser exited before completing checks"));
const timer = setTimeout(() => finish("Timeout"), 25000);
try {
  const result = await done;
  if (result !== "ok " + Object.keys(samples).length) throw new Error(result);
  console.log("Local document preview checks", result);
} finally {
  clearTimeout(timer);
  browser.kill();
  server.close();
  server.closeAllConnections();
}
