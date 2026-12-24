// Node 22.13+, synthetic local data only. Measures the storage part, not native UI startup.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { closeSync, existsSync, fsyncSync, mkdtempSync, openSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

const COUNT = 20_000, PAGE = 50, TRIALS = 20;
const accountRows = Array.from({ length: 32 }, (_, i) => ({ providerId: "muse", uuid: "mock-" + i, alias: "Test " + i }));
function synthetic(id) {
  return { id, role: "assistant", content: "模拟消息 " + id + " " + "example text ".repeat(18), status: "done", createdAtMs: id };
}
function write(path, value, interrupt = false) {
  const bytes = Buffer.from(JSON.stringify(value));
  const fd = openSync(path + ".next", "w");
  try {
    writeFileSync(fd, bytes);
    fsyncSync(fd);
  } finally { closeSync(fd); }
  if (interrupt) process.exit(77);
  renameSync(path + ".next", path);
  return bytes.length;
}
function prepare(base) {
  const messages = Array.from({ length: COUNT }, (_, i) => synthetic(i + 1));
  write(join(base, "full"), { accounts: accountRows, groupChats: [{ id: 1, messages }] });
  write(join(base, "index"), { accounts: accountRows, groupChats: [{ id: 1 }] });
  for (let i = 0; i < COUNT; i += PAGE) write(join(base, "page-" + (i / PAGE)), messages.slice(i, i + PAGE));
  const db = new DatabaseSync(join(base, "sample.db"));
  db.exec("PRAGMA journal_mode=WAL; CREATE TABLE accounts (id INTEGER PRIMARY KEY, data TEXT);" +
    "CREATE TABLE messages (chat INTEGER, id INTEGER, data TEXT, PRIMARY KEY(chat,id)) WITHOUT ROWID; BEGIN");
  const add = db.prepare("INSERT INTO accounts VALUES (?,?)");
  accountRows.forEach((row, i) => add.run(i, JSON.stringify(row)));
  const message = db.prepare("INSERT INTO messages VALUES (1,?,?)");
  for (const row of messages) message.run(row.id, JSON.stringify(row));
  db.exec("COMMIT");
  db.close();
}

function measure(base, format, trial, interrupt, verify) {
  const file = name => join(base, name);
  const json = name => JSON.parse(readFileSync(file(name), "utf8"));
  const paged = format === "paged", sql = format === "sqlite";
  const start = performance.now();
  let data, db;
  if (sql) {
    db = new DatabaseSync(file("sample.db"));
    db.exec("PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=0");
    data = { accounts: db.prepare("SELECT data FROM accounts ORDER BY id").all().map(row => JSON.parse(row.data)) };
  } else data = json(paged ? "index" : "full");
  const accountsMs = performance.now() - start;
  assert.deepEqual(data.accounts, accountRows);
  function page(p) {
    if (sql) return db.prepare("SELECT data FROM messages WHERE chat=1 AND id>? ORDER BY id LIMIT ?")
      .all(p * PAGE, PAGE).map(row => JSON.parse(row.data));
    if (paged) return json("page-" + p);
    return data.groupChats[0].messages.slice(p * PAGE, (p + 1) * PAGE);
  }
  const index = 5 + (trial * 17) % 390;
  const before = performance.now();
  const rows = page(index);
  const historyMs = performance.now() - before;
  assert.equal(rows.length, PAGE);
  assert.deepEqual(rows[0], synthetic(index * PAGE + 1));
  const last = COUNT / PAGE;
  if (verify) {
    const tail = page(last);
    assert.deepEqual(tail, Array.from({ length: TRIALS }, (_, i) => synthetic(COUNT + i + 1)));
    db?.close();
    return;
  }
  const next = synthetic(COUNT + trial + 1);
  const t = performance.now();
  let bytes;
  if (sql) {
    // WAL frame growth only. Checkpoint writes to the main file are additional.
    const size = () => existsSync(file("sample.db-wal")) ? statSync(file("sample.db-wal")).size : 0;
    const previous = size();
    db.exec("BEGIN IMMEDIATE");
    db.prepare("INSERT INTO messages VALUES (1,?,?)").run(next.id, JSON.stringify(next));
    if (interrupt) process.exit(77);
    db.exec("COMMIT");
    bytes = size() - previous;
  } else if (paged) {
    const tail = trial ? page(last) : [];
    tail.push(next);
    bytes = write(file("page-" + last), tail, interrupt);
  } else {
    data.groupChats[0].messages.push(next);
    bytes = write(file("full"), data, interrupt);
  }
  const appendMs = performance.now() - t;
  db?.close();
  console.log(JSON.stringify({ accountsMs, historyMs, appendMs, bytes, peakMiB: process.resourceUsage().maxRSS / 1024 }));
}

if (process.argv[2] === "--worker" && process.env.AGENTME_BENCH_DIR === process.argv[3] && process.argv[3]?.startsWith(join(tmpdir(), "agentme-synthetic-"))) {
  // Worker arguments are provided by the parent process only.
  const [, , , dir, kind, n, mode] = process.argv;
  measure(dir, kind, Number(n), mode === "interrupt", mode === "verify");
} else {
  const dir = mkdtempSync(join(tmpdir(), "agentme-synthetic-"));
  prepare(dir);
  const kinds = ["full", "paged", "sqlite"];
  function run(kind, n, mode = "measure") {
    const result = spawnSync(process.execPath, ["--no-warnings", fileURLToPath(import.meta.url), "--worker", dir, kind, String(n), mode], {
      encoding: "utf8", env: { ...process.env, AGENTME_BENCH_DIR: dir }, timeout: 15000,
    });
    assert.equal(result.status, mode === "interrupt" ? 77 : 0, result.error?.message ?? result.stderr);
    if (mode === "measure") return JSON.parse(result.stdout);
  }
  const samples = Object.fromEntries(kinds.map(k => [k, []]));
  for (let n = 0; n < TRIALS; n++) {
    for (const kind of kinds) samples[kind].push(run(kind, n));
  }
  const table = {};
  for (const kind of kinds) {
    run(kind, TRIALS, "interrupt");
    run(kind, TRIALS, "verify");
    const stats = {};
    for (const key of Object.keys(samples[kind][0])) {
      const values = samples[kind].map(v => v[key]).sort((a, b) => a - b);
      const at = p => values[Math.ceil(TRIALS * p) - 1].toFixed(3);
      stats[key] = at(0.5) + " / " + at(0.95);
    }
    table[kind] = { ...stats, recovered: true };
  }
  console.log("p50 / p95 in fresh processes, OS cache retained. SQLite bytes exclude checkpoints.", { COUNT, PAGE, TRIALS });
  console.table(table);
}
