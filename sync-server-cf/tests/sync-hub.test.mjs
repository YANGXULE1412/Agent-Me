import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import worker, { SyncHubDO } from "../src/index.js";

class MockWebSocket {
  constructor() {
    this.peer = null;
    this.attachment = null;
    this.inbox = [];
    this.closed = false;
    this.closeCode = null;
  }

  send(msg) {
    if (this.closed || !this.peer) return;
    this.peer.inbox.push(typeof msg === "string" ? msg : String(msg));
  }

  close(code = 1000) {
    this.closed = true;
    this.closeCode = code;
    if (this.peer && !this.peer.closed) {
      this.peer.closed = true;
      this.peer.closeCode = code;
    }
  }

  serializeAttachment(data) {
    this.attachment = data;
  }

  deserializeAttachment() {
    return this.attachment;
  }
}

function createMockHarness(envOverrides = {}) {
  const db = new DatabaseSync(":memory:");
  const socketMap = new Map();

  const ctx = {
    storage: {
      sql: {
        exec(query, ...params) {
          const trimmed = query.trim();
          const upper = trimmed.toUpperCase();
          if (
            upper.startsWith("CREATE ") ||
            upper.startsWith("INSERT ") ||
            upper.startsWith("UPDATE ") ||
            upper.startsWith("DELETE ")
          ) {
            if (trimmed.includes(";")) {
              db.exec(trimmed);
            } else {
              db.prepare(trimmed).run(...params);
            }
            return { toArray: () => [] };
          }
          const rows = db.prepare(trimmed).all(...params);
          return { toArray: () => rows };
        },
      },
      transactionSync(fn) {
        db.exec("BEGIN");
        try {
          const res = fn();
          db.exec("COMMIT");
          return res;
        } catch (err) {
          db.exec("ROLLBACK");
          throw err;
        }
      },
    },
    acceptWebSocket(ws, tags = []) {
      socketMap.set(ws, new Set(tags));
    },
    getWebSockets(tag) {
      const list = [];
      for (const [ws, tags] of socketMap.entries()) {
        if (!ws.closed && (!tag || tags.has(tag))) {
          list.push(ws);
        }
      }
      return list;
    },
  };

  let hub = null;
  const env = {
    ALLOW_REGISTER: "first_only",
    ...envOverrides,
    SYNC_HUB: {
      idFromName(name) {
        return name;
      },
      get() {
        if (!hub) {
          hub = new SyncHubDO(ctx, env);
        }
        return hub;
      },
    },
  };

  const NativeResponse = globalThis.Response;
  globalThis.Response = class extends NativeResponse {
    constructor(body, init) {
      if (init && init.status === 101 && init.webSocket) {
        return {
          status: 101,
          ok: false,
          webSocket: init.webSocket,
          headers: new Headers(),
        };
      }
      super(body, init);
    }
  };

  globalThis.WebSocketPair = class {
    constructor() {
      const client = new MockWebSocket();
      const server = new MockWebSocket();
      client.peer = server;
      server.peer = client;
      this[0] = client;
      this[1] = server;
    }
  };

  async function req(method, path, { token, json, body, headers: extraHeaders, signal } = {}) {
    const headers = { ...(extraHeaders ?? {}) };
    if (token) headers.Authorization = `Bearer ${token}`;
    let payload = body;
    if (json !== undefined) {
      headers["Content-Type"] = "application/json";
      payload = JSON.stringify(json);
    }
    const request = new Request(`https://sync.example.com${path}`, {
      method,
      headers,
      body: payload,
      signal,
    });
    return worker.fetch(request, env);
  }

  async function openWs(token) {
    const request = new Request("https://sync.example.com/v1/ws", {
      method: "GET",
      headers: {
        Authorization: `Bearer ${token}`,
        Upgrade: "websocket",
      },
    });
    const res = await worker.fetch(request, env);
    assert.equal(res.status, 101);
    const client = res.webSocket;
    assert.ok(client);
    return {
      client,
      async sendJson(obj) {
        await hub.webSocketMessage(client.peer, JSON.stringify(obj));
      },
    };
  }

  function restartHub() {
    hub = new SyncHubDO(ctx, env);
    return hub;
  }

  return { req, openWs, db, restartHub };
}

test("first_only lock, login, devices, chunked snapshot, events, ws broadcast, and blobs", async () => {
  const { req, openWs } = createMockHarness({ ALLOW_REGISTER: "first_only" });

  // 1. Initial health
  const h1 = await req("GET", "/health");
  assert.equal(h1.status, 200);
  const h1Json = await h1.json();
  assert.equal(h1Json.registrationOpen, true);
  assert.equal(h1Json.hasUsers, false);

  // 2. Register user 1
  const r1 = await req("POST", "/v1/auth/register", {
    json: {
      username: "Alice",
      password: "secret-password-1",
      deviceName: "Mac Studio",
      platform: "macos",
    },
  });
  assert.equal(r1.status, 200);
  const u1 = await r1.json();
  assert.equal(u1.username, "alice");
  assert.ok(u1.accessToken);
  assert.ok(u1.deviceId);

  // 3. Health now locks public registration
  const h2 = await (await req("GET", "/health")).json();
  assert.equal(h2.registrationOpen, false);
  assert.equal(h2.hasUsers, true);

  const r2Blocked = await req("POST", "/v1/auth/register", {
    json: { username: "bob", password: "secret-password-2" },
  });
  assert.equal(r2Blocked.status, 403);
  assert.equal((await r2Blocked.json()).error, "register_locked");

  // 4. Login device 2
  const l2 = await req("POST", "/v1/auth/login", {
    json: {
      username: "alice",
      password: "secret-password-1",
      deviceName: "iPhone",
      platform: "ios",
    },
  });
  assert.equal(l2.status, 200);
  const d2 = await l2.json();
  assert.notEqual(d2.deviceId, u1.deviceId);

  // 5. Open WebSockets on device 1 and device 2
  const ws1 = await openWs(u1.accessToken);
  const ws2 = await openWs(d2.accessToken);
  assert.equal(JSON.parse(ws1.client.inbox.shift()).type, "welcome");
  assert.equal(JSON.parse(ws2.client.inbox.shift()).type, "welcome");

  await ws1.sendJson({ type: "ping" });
  assert.equal(JSON.parse(ws1.client.inbox.shift()).type, "pong");

  // 6. Multi-chunk snapshot (> 1.1 MB) PUT/GET + optimistic conflict + WS notify
  const bigSnapshot = "X".repeat(1_150_000);
  const p1 = await req("PUT", "/v1/snapshot", {
    token: u1.accessToken,
    json: { payload: bigSnapshot, expectedRevision: 0 },
  });
  assert.equal(p1.status, 200);
  const p1Json = await p1.json();
  assert.equal(p1Json.revision, 1);

  assert.equal(ws1.client.inbox.length, 0);
  assert.equal(ws2.client.inbox.length, 1);
  const snapNotice = JSON.parse(ws2.client.inbox.shift());
  assert.equal(snapNotice.type, "snapshot_updated");
  assert.equal(snapNotice.revision, 1);

  const conflict = await req("PUT", "/v1/snapshot", {
    token: d2.accessToken,
    json: { payload: "stale", expectedRevision: 0 },
  });
  assert.equal(conflict.status, 409);
  assert.equal((await conflict.json()).currentRevision, 1);

  const gotSnap = await (await req("GET", "/v1/snapshot", { token: d2.accessToken })).json();
  assert.equal(gotSnap.exists, true);
  assert.equal(gotSnap.revision, 1);
  assert.equal(gotSnap.payload, bigSnapshot);

  // 7. Events push, dedup, WS broadcast, cursor pull
  const evPush = await req("POST", "/v1/events", {
    token: u1.accessToken,
    json: {
      events: [
        { eventId: "ev-1", kind: "group_message_upsert", entityId: "g1:m1", ciphertext: "cipher-1" },
        { eventId: "ev-1", kind: "group_message_upsert", entityId: "g1:m1", ciphertext: "cipher-1" },
        { eventId: "ev-2", kind: "note_upsert", entityId: "n1", ciphertext: "cipher-2" },
      ],
    },
  });
  assert.equal(evPush.status, 200);
  const evPushJson = await evPush.json();
  assert.equal(evPushJson.accepted, 2);
  assert.equal(evPushJson.latestSeq, 2);

  assert.equal(ws1.client.inbox.length, 0);
  const wsEv = JSON.parse(ws2.client.inbox.shift());
  assert.equal(wsEv.type, "events");
  assert.equal(wsEv.events.length, 2);

  const page1 = await (await req("GET", "/v1/events?since=0&limit=1", { token: d2.accessToken })).json();
  assert.equal(page1.hasMore, true);
  assert.equal(page1.events.length, 1);
  assert.equal(page1.events[0].eventId, "ev-1");

  const page2 = await (await req("GET", "/v1/events?since=1&limit=10", { token: d2.accessToken })).json();
  assert.equal(page2.hasMore, false);
  assert.equal(page2.events.length, 1);
  assert.equal(page2.events[0].eventId, "ev-2");

  // 8. Multi-chunk encrypted blob (> 600 KB)
  const blobBytes = new Uint8Array(650_000);
  for (let i = 0; i < blobBytes.length; i += 1) blobBytes[i] = i % 251;
  const shaHex = Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", blobBytes)),
    (b) => b.toString(16).padStart(2, "0")
  ).join("");

  assert.equal((await req("HEAD", `/v1/blobs/${shaHex}`, { token: u1.accessToken })).status, 404);
  assert.equal(
    (await req("PUT", `/v1/blobs/${"0".repeat(64)}`, { token: u1.accessToken, body: blobBytes })).status,
    400
  );
  assert.equal(
    (await req("PUT", `/v1/blobs/${shaHex}`, { token: u1.accessToken, body: blobBytes })).status,
    200
  );
  assert.equal((await req("HEAD", `/v1/blobs/${shaHex}`, { token: d2.accessToken })).status, 200);
  const gotBlob = new Uint8Array(
    await (await req("GET", `/v1/blobs/${shaHex}`, { token: d2.accessToken })).arrayBuffer()
  );
  assert.deepEqual(gotBlob, blobBytes);

  // 9. Devices & revoke disconnects WS + invalidates token
  const devList = await (await req("GET", "/v1/auth/devices", { token: u1.accessToken })).json();
  assert.equal(devList.devices.length, 2);

  const rev = await req("DELETE", `/v1/auth/devices/${d2.deviceId}`, { token: u1.accessToken });
  assert.equal(rev.status, 200);
  assert.equal(ws2.client.closed, true);

  const staleAccess = await req("GET", "/v1/events", { token: d2.accessToken });
  assert.equal(staleAccess.status, 401);
});

test("ALLOW_REGISTER=true enforces INVITE_CODE", async () => {
  const { req } = createMockHarness({
    ALLOW_REGISTER: "true",
    INVITE_CODE: "secret-invite",
  });

  const bad = await req("POST", "/v1/auth/register", {
    json: { username: "user1", password: "password123", inviteCode: "wrong" },
  });
  assert.equal(bad.status, 403);

  const good = await req("POST", "/v1/auth/register", {
    json: { username: "user1", password: "password123", inviteCode: "secret-invite" },
  });
  assert.equal(good.status, 200);
});

test("device poll splits UTF-8 jobs within 32 KiB and preserves FIFO order", () => {
  const hub = Object.create(SyncHubDO.prototype);
  const jobs = Array.from({ length: 9 }, (_, i) => ({
    id: String(i), action: "type", args: { text: "测".repeat(2000) }
  }));
  const slot = { queue: jobs.map(job => ({ job, resolve() {} })), inFlight: new Map() };
  const legacy = hub.drainQueuedBrowserJobs(slot);
  assert.equal(legacy.length, 4);
  assert.ok(Buffer.byteLength(JSON.stringify({ jobs: legacy, job: legacy[0] })) <= 32768);
  assert.equal(slot.inFlight.size, 4);
  let compact;
  slot.pollJobsOnly = true;
  slot.pollResolve = batch => { compact = batch; };
  hub.wakeBrowserShareSlot(slot);
  assert.equal(compact.length, 5);
  assert.ok(Buffer.byteLength(JSON.stringify({ jobs: compact })) <= 32768);
  assert.deepEqual([...legacy, ...compact], jobs);
  assert.equal(slot.inFlight.size, jobs.length);
  assert.equal(slot.queue.length, 0);
});

test("browser relay registration, read-only MCP tools/list, and FIFO device turn execution", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "first_only" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfuser", password: "password123" },
    })
  ).json();

  const deviceKey = "dev_" + "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6";
  const museKey = "muse_" + "z9y8x7w6v5u4t3s2r1q0p9o8n7m6l5k4";
  const reg = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: true, background: true },
  });
  assert.equal(reg.status, 200);

  const lease = crypto.randomUUID();
  const start = await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-host", background: true, readOnly: true },
  });
  assert.equal(start.status, 200);

  const listResp = await (
    await req("POST", "/browser/mcp", {
      token: museKey,
      json: { jsonrpc: "2.0", id: 1, method: "tools/list" },
    })
  ).json();
  assert.equal(
    listResp.result.tools.every((t) => t.annotations.readOnlyHint === true),
    true
  );
  assert.equal(
    listResp.result.tools.some((t) => t.name === "agentme_browser_search"),
    true
  );
  assert.equal(
    listResp.result.tools.some((t) => t.name === "agentme_browser_click"),
    false
  );

  const callPromise = req("POST", "/browser/mcp", {
    token: museKey,
    json: {
      jsonrpc: "2.0",
      id: 2,
      method: "tools/call",
      params: { name: "agentme_browser_search", arguments: { query: "cloud sync" } },
    },
  });

  const poll = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.equal(poll.job.action, "search");
  assert.equal(poll.job.args.query, "cloud sync");
  assert.equal(poll.job.account, "acc-host");

  const done = await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: poll.job.id, isError: false, text: "ok-cf-search" },
  });
  assert.equal(done.status, 200);

  const callJson = await (await callPromise).json();
  assert.equal(callJson.result.content[0].text, "ok-cf-search");

  const stop = await req("POST", "/browser/device/stop", {
    token: deviceKey,
    json: { lease },
  });
  assert.equal(stop.status, 200);
});

test("browser relay batches parallel caller jobs and resolves out of order", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "first_only" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfparallel", password: "password123" },
    })
  ).json();

  const deviceKey = "dev_" + "11112222333344445555666677778888";
  const museKey = "muse_" + "99990000aaaabbbbccccddddeeeeffff";
  await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: true, background: true },
  });

  const lease = crypto.randomUUID();
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: crypto.randomUUID(), background: true, readOnly: true },
  });

  const initResp = await req("POST", "/browser/mcp", {
    token: museKey,
    json: { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25" } },
  });
  assert.equal(initResp.status, 200);
  const sid = initResp.headers.get("mcp-session-id");
  assert.ok(sid && sid.startsWith("sess_"));

  const p1 = req("POST", "/browser/mcp/muse-1", {
    token: museKey,
    json: {
      jsonrpc: "2.0",
      id: 2,
      method: "tools/call",
      params: { name: "agentme_browser_search", arguments: { query: "q1" } },
    },
  });
  const p2 = req("POST", "/browser/mcp/muse-2", {
    token: museKey,
    json: {
      jsonrpc: "2.0",
      id: 3,
      method: "tools/call",
      params: { name: "agentme_browser_search", arguments: { query: "q2" } },
    },
  });

  const poll = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.equal(Array.isArray(poll.jobs), true);
  assert.equal(poll.jobs.length, 2);

  const j1 = poll.jobs.find((j) => j.account === "muse-1");
  const j2 = poll.jobs.find((j) => j.account === "muse-2");
  assert.ok(j1 && j2);

  // Resolve j2 before j1 (out of order)
  const res2 = await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: j2.id, isError: false, text: "ans-2" },
  });
  assert.equal(res2.status, 200);
  const res1 = await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: j1.id, isError: false, text: "ans-1" },
  });
  assert.equal(res1.status, 200);

  const [out1, out2] = await Promise.all([p1.then((r) => r.json()), p2.then((r) => r.json())]);
  assert.equal(out1.result.content[0].text, "ans-1");
  assert.equal(out2.result.content[0].text, "ans-2");

  const stop = await req("POST", "/browser/device/stop", {
    token: deviceKey,
    json: { lease },
  });
  assert.equal(stop.status, 200);
});

test("browser share lease survives a Durable Object restart without persisting command contents", async () => {
  const { req, restartHub, db } = createMockHarness({
    ALLOW_REGISTER: "first_only",
    MCP_CALL_TIMEOUT_MS: 60,
  });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfrestart", password: "password123" },
    })
  ).json();
  const deviceKey = "dev_" + "4444555566667777888899990000aaaa";
  const museKey = "muse_" + "bbbbccccddddeeeeffff111122223333";
  await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: false, background: true },
  });
  const lease = crypto.randomUUID();
  const started = await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-restart", background: true, readOnly: false },
  });
  assert.equal(started.status, 200);

  const rpc = {
    jsonrpc: "2.0",
    id: 42,
    method: "tools/call",
    params: {
      name: "agentme_browser_type",
      arguments: {
        observation: "123e4567-e89b-12d3-a456-426614174000",
        element: "1",
        text: "secret-value-that-must-not-be-stored",
      },
    },
  };
  const callPromise = req("POST", "/browser/mcp", { token: museKey, json: rpc });
  const poll = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.ok(poll.job && poll.job.id);
  const persistedJob = db
    .prepare("SELECT job_json, result_text FROM browser_share_jobs WHERE job_id = ?")
    .get(poll.job.id);
  assert.ok(persistedJob);
  assert.equal(String(persistedJob.job_json).includes("secret-value-that-must-not-be-stored"), false);
  assert.equal(persistedJob.result_text, null);

  const restoredHub = restartHub();
  const resumed = await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-restart", background: true, readOnly: false },
  });
  assert.equal(resumed.status, 200);
  const userId = String(db.prepare("SELECT id FROM users WHERE username = ?").get("cfrestart").id);
  const restoredSlot = restoredHub.browserShares.get(userId);
  assert.ok(restoredSlot);
  assert.equal(typeof restoredSlot.inFlight.get(poll.job.id).timedOutAtMs, "number");

  const timedOut = await (await callPromise).json();
  assert.equal(timedOut.result.isError, true);
  const late = await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: poll.job.id, isError: false, text: "recovered-read" },
  });
  assert.equal(late.status, 200);
  assert.equal((await late.json()).late, true);

  const retryPromise = req("POST", "/browser/mcp", { token: museKey, json: rpc });
  const retryPoll = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.ok(retryPoll.job && retryPoll.job.id);
  await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: retryPoll.job.id, isError: false, text: "recovered-after-retry" },
  });
  const retry = await (await retryPromise).json();
  assert.equal(retry.result.content[0].text, "recovered-after-retry");
  assert.equal(retry.result.isError, false);
});

test("browser restart tombstones stay bounded in memory and SQLite", async () => {
  const { req, restartHub, db } = createMockHarness({ ALLOW_REGISTER: "first_only" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfbounded", password: "password123" },
    })
  ).json();
  const deviceKey = "dev_" + "99990000aaaabbbbccccddddeeee1111";
  const museKey = "muse_" + "22223333444455556666777788889999";
  await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: false, background: true },
  });
  const lease = crypto.randomUUID();
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-bounded", background: true, readOnly: false },
  });

  const userId = String(db.prepare("SELECT id FROM users WHERE username = ?").get("cfbounded").id);
  const now = Date.now();
  const insertJob = db.prepare(
    `INSERT INTO browser_share_jobs
      (user_id, job_id, rpc_key, job_json, state, created_at_ms, updated_at_ms, timed_out_at_ms, result_is_error, result_text)
     VALUES (?, ?, ?, ?, 'inflight', ?, ?, NULL, NULL, NULL)`
  );
  for (let i = 0; i < 129; i += 1) {
    const id = `job-${String(i).padStart(3, "0")}`;
    insertJob.run(
      userId,
      id,
      `rpc-${id}`,
      JSON.stringify({ id, action: "read", account: "acc-bounded", args: {} }),
      now,
      now
    );
  }

  const restoredHub = restartHub();
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-bounded", background: true, readOnly: false },
  });
  const slot = restoredHub.browserShares.get(userId);
  assert.ok(slot);
  assert.equal(slot.inFlight.size, 129);
  assert.equal(
    [...slot.inFlight.values()].every((entry) => typeof entry.timedOutAtMs === "number"),
    true
  );

  const stale = await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: "job-000", isError: false, text: "stale" },
  });
  assert.equal(stale.status, 409);
  const remaining = db
    .prepare("SELECT COUNT(*) AS count FROM browser_share_jobs WHERE user_id = ?")
    .get(userId);
  assert.equal(Number(remaining.count), 128);
});

test("browser relay registration rejects key collision without evicting existing user", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "true" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "alice", password: "password123" },
    })
  ).json();
  const u2 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "bob", password: "password123" },
    })
  ).json();

  const aliceDev = "dev_" + "aaaa1111bbbb2222cccc3333dddd4444";
  const aliceMuse = "muse_" + "eeee5555ffff66660000777788889999";
  const bobDev = "dev_" + "12341234123412341234123412341234";

  const reg1 = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey: aliceDev, museKey: aliceMuse, readOnly: false, background: true },
  });
  assert.equal(reg1.status, 200);

  const duplicatePrimaryMember = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: {
      deviceKey: "dev_primary_member_" + "111122223333444455556666",
      museKey: aliceMuse,
      members: [{ account: "acc_alice_member", museKey: aliceMuse }],
    },
  });
  assert.equal(duplicatePrimaryMember.status, 400);

  // Bob collides with Alice's museKey -> must receive 409 and NOT delete Alice's pairing
  const reg2 = await req("POST", "/v1/browser/device/register", {
    token: u2.accessToken,
    json: { deviceKey: bobDev, museKey: aliceMuse, readOnly: false, background: true },
  });
  assert.equal(reg2.status, 409);

  // Alice's pairing still works
  const startAlice = await req("POST", "/browser/device/start", {
    token: aliceDev,
    json: { lease: crypto.randomUUID(), account: "acc-alice", background: true, readOnly: false },
  });
  assert.equal(startAlice.status, 200);
});

test("default /browser/mcp ignores generated sess_ session header as Muse caller ID", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "first_only" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfsess", password: "password123" },
    })
  ).json();

  const deviceKey = "dev_" + "bbbb2222cccc3333dddd4444eeee5555";
  const museKey = "muse_" + "ffff66667777888899990000aaaa1111";
  await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: false, background: true },
  });
  const lease = crypto.randomUUID();
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-host", background: true, readOnly: false },
  });

  const initResp = await req("POST", "/browser/mcp", {
    token: museKey,
    json: { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25" } },
  });
  const sid = initResp.headers.get("mcp-session-id");
  assert.ok(sid && sid.startsWith("sess_"));

  const callP = req("POST", "/browser/mcp", {
    token: museKey,
    headers: { "mcp-session-id": sid },
    json: {
      jsonrpc: "2.0",
      id: 2,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });

  const poll = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.equal(poll.job.account, "acc-host");

  await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: poll.job.id, isError: false, text: "ok-sess" },
  });
  const out = await (await callP).json();
  assert.equal(out.result.content[0].text, "ok-sess");
});

test("pairing member keys isolate MCP identities and late dispatched results succeed cleanly", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "first_only", MCP_CALL_TIMEOUT_MS: 80 });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfmember", password: "password123" },
    })
  ).json();

  const deviceKey = "dev_" + "11112222333344445555666677778888";
  const musePrimary = "muse_" + "99998888777766665555444433332222";
  const museKeyA = "muse_a_" + "aaaa1111bbbb2222cccc3333dddd4444";
  const museKeyB = "muse_b_" + "eeee5555ffff6666aaaa7777bbbb8888";

  const reg = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: {
      deviceKey,
      museKey: musePrimary,
      readOnly: true,
      background: true,
      members: [
        { account: "acc_alpha", museKey: museKeyA },
        { account: "acc_beta", museKey: museKeyB },
      ],
    },
  });
  assert.equal(reg.status, 200);

  const lease = crypto.randomUUID();
  const start = await (
    await req("POST", "/browser/device/start", {
      token: deviceKey,
      json: { lease, account: "acc_host", background: true, readOnly: true },
    })
  ).json();
  assert.deepEqual(start.members, ["acc_host", "acc_alpha", "acc_beta"]);

  const initA = await req("POST", "/mcp", {
    token: museKeyA,
    json: { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-11-25" } },
  });
  const sidA = initA.headers.get("mcp-session-id");
  assert.ok(sidA && sidA.startsWith("sess_"));

  // Explicit mismatched path caller is forbidden.
  const mismatch = await req("POST", "/mcp/acc_beta", {
    token: museKeyA,
    json: {
      jsonrpc: "2.0",
      id: 2,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });
  assert.equal(mismatch.status, 403);

  // Calling with museKeyB + sidA still attributes strictly to acc_beta.
  const callB = req("POST", "/mcp", {
    token: museKeyB,
    headers: { "mcp-session-id": sidA },
    json: {
      jsonrpc: "2.0",
      id: 3,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });

  const poll1 = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.equal(poll1.job.account, "acc_beta");

  const timeoutJson = await (await callB).json();
  assert.equal(timeoutJson.result.isError, true);

  // Late result after 80ms timeout must return 200 { ok: true, late: true }
  const lateRes = await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: poll1.job.id, isError: false, text: "late-cf" },
  });
  assert.equal(lateRes.status, 200);
  assert.deepEqual(await lateRes.json(), { ok: true, late: true });

  // Subsequent call on same lease succeeds.
  const callA = req("POST", "/mcp", {
    token: museKeyA,
    json: {
      jsonrpc: "2.0",
      id: 4,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });
  const poll2 = await (
    await req("POST", "/browser/device/poll", {
      token: deviceKey,
      json: { lease },
    })
  ).json();
  assert.equal(poll2.job.account, "acc_alpha");
  await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: poll2.job.id, isError: false, text: "fresh-cf" },
  });
  const outA = await (await callA).json();
  assert.equal(outA.result.content[0].text, "fresh-cf");
});

test("pairing registration rollback preserves previous pairing and active share slot", async () => {
  const { req, db } = createMockHarness({ ALLOW_REGISTER: "true" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cf_rollback", password: "password123" },
    })
  ).json();

  const deviceKey1 = "dev_rb1_" + "1111222233334444555566667777";
  const museKey1 = "muse_rb1_" + "aaaa1111bbbb2222cccc3333dddd";
  const reg1 = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey: deviceKey1, museKey: museKey1, readOnly: true, background: true },
  });
  assert.equal(reg1.status, 200);

  const lease = crypto.randomUUID();
  const startRes = await req("POST", "/browser/device/start", {
    token: deviceKey1,
    json: { lease, account: "acc_orig", background: true, readOnly: true },
  });
  assert.equal(startRes.status, 200);

  // Force SQLite insert failure mid-transaction on browser_pairing_members after DELETEs + pairing INSERT
  db.exec(`
    CREATE TRIGGER fail_member_insert BEFORE INSERT ON browser_pairing_members
    BEGIN
      SELECT RAISE(ABORT, 'simulated conflict');
    END;
  `);
  const deviceKey2 = "dev_rb2_" + "9999888877776666555544443333";
  const museKey2 = "muse_rb2_" + "eeee5555ffff6666aaaa7777bbbb";
  const reg2 = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: {
      deviceKey: deviceKey2,
      museKey: museKey2,
      members: [{ account: "acc_new", museKey: "muse_rb_member_" + "7777888899990000aaaabbbb" }],
    },
  });
  assert.equal(reg2.status, 409);
  db.exec("DROP TRIGGER fail_member_insert;");

  // Original pairing and live lease must still accept calls and poll.
  const callP = req("POST", "/mcp", {
    token: museKey1,
    json: {
      jsonrpc: "2.0",
      id: 9,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });
  const poll = await req("POST", "/browser/device/poll", {
    token: deviceKey1,
    json: { lease },
  });
  assert.equal(poll.status, 200);
  const pollJson = await poll.json();
  assert.equal(pollJson.job.account, "acc_orig");
  await req("POST", "/browser/device/result", {
    token: deviceKey1,
    json: { lease, id: pollJson.job.id, isError: false, text: "still-alive" },
  });
  const callJson = await (await callP).json();
  assert.equal(callJson.result.content[0].text, "still-alive");
});

test("/browser/device/start updates existing lease settings and validates protocol/observation/decode", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "true" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cf_start_upd", password: "password123" },
    })
  ).json();

  // Malformed percent-encoding on device DELETE and blob HEAD must return 400
  const badDev = await req("DELETE", "/v1/auth/devices/%E0%A4%A", { token: u1.accessToken });
  assert.equal(badDev.status, 400);
  const badBlob = await req("HEAD", "/v1/blobs/%E0%A4%A", { token: u1.accessToken });
  assert.equal(badBlob.status, 400);

  const deviceKey = "dev_upd_" + "1111222233334444555566667777";
  const museKey = "muse_upd_" + "aaaa1111bbbb2222cccc3333dddd";
  const reg = await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: false, background: true },
  });
  assert.equal(reg.status, 200);

  const lease = crypto.randomUUID();
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc_1", background: true, readOnly: true },
  });
  // Update existing lease to readOnly=false, background=false, hostAccount="acc_2"
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc_2", background: false, readOnly: false },
  });

  const toolsAfterStart = await (
    await req("POST", "/mcp", {
      token: museKey,
      json: { jsonrpc: "2.0", id: 10, method: "tools/list", params: {} },
    })
  ).json();
  assert.ok(
    toolsAfterStart.result.tools.some((t) => t.name === "agentme_browser_click"),
    "readOnly=false update must expose interactive tools like agentme_browser_click"
  );

  // Unsupported MCP-Protocol-Version header returns 400
  const badProto = await req("POST", "/mcp", {
    token: museKey,
    headers: { "mcp-protocol-version": "1999-01-01" },
    json: { jsonrpc: "2.0", id: 1, method: "ping" },
  });
  assert.equal(badProto.status, 400);

  // readOnly=false exposes navigate with observation; invalid UUID observation returns -32602
  const badObs = await (
    await req("POST", "/mcp", {
      token: museKey,
      json: {
        jsonrpc: "2.0",
        id: 2,
        method: "tools/call",
        params: {
          name: "agentme_browser_navigate",
          arguments: { observation: "not-a-uuid", url: "https://example.com" },
        },
      },
    })
  ).json();
  assert.equal(badObs.error.code, -32602);

  // Valid UUID observation must dispatch and succeed under updated readOnly=false lease
  const validObs = crypto.randomUUID();
  const navCall = req("POST", "/mcp", {
    token: museKey,
    json: {
      jsonrpc: "2.0",
      id: 11,
      method: "tools/call",
      params: {
        name: "agentme_browser_navigate",
        arguments: { observation: validObs, url: "https://example.com" },
      },
    },
  });
  const navPoll = await (
    await req("POST", "/browser/device/poll", { token: deviceKey, json: { lease } })
  ).json();
  assert.equal(navPoll.job.action, "navigate");
  assert.equal(navPoll.job.args.observation, validObs);
  assert.equal(navPoll.job.account, "acc_2");
  await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: navPoll.job.id, isError: false, text: "nav-ok" },
  });
  const navOut = await (await navCall).json();
  assert.equal(navOut.result.content[0].text, "nav-ok");

  // Updated hostAccount is used for dispatching
  const readCall = req("POST", "/mcp", {
    token: museKey,
    json: {
      jsonrpc: "2.0",
      id: 3,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });
  const poll = await (
    await req("POST", "/browser/device/poll", { token: deviceKey, json: { lease } })
  ).json();
  assert.equal(poll.job.account, "acc_2");
  await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: poll.job.id, isError: false, text: "ok-upd" },
  });
  const out = await (await readCall).json();
  assert.equal(out.result.content[0].text, "ok-upd");
});

test("browser device start cannot escalate a read-only or foreground-only pairing", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "first_only" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cf_policy", password: "password123" },
    })
  ).json();

  const deviceKey = "dev_policy_" + "1111222233334444555566667777";
  const museKey = "muse_policy_" + "aaaa1111bbbb2222ccccddddeeee";
  await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: true, background: false },
  });
  const lease = crypto.randomUUID();
  const initial = await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-policy", background: false, readOnly: true },
  });
  assert.equal(initial.status, 200);

  const backgroundEscalation = await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-policy-new", background: true, readOnly: true },
  });
  assert.equal(backgroundEscalation.status, 403);

  const writeEscalation = await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc-policy-new", background: false, readOnly: false },
  });
  assert.equal(writeEscalation.status, 403);

  const tools = await (
    await req("POST", "/browser/mcp", {
      token: museKey,
      json: { jsonrpc: "2.0", id: 1, method: "tools/list", params: {} },
    })
  ).json();
  assert.equal(tools.result.tools.some((tool) => tool.name === "agentme_browser_click"), false);
});

test("aborting /browser/device/poll clears waiter so immediate reconnect succeeds without 409", async () => {
  const { req } = createMockHarness({ ALLOW_REGISTER: "first_only" });
  const u1 = await (
    await req("POST", "/v1/auth/register", {
      json: { username: "cfabort", password: "password123" },
    })
  ).json();

  const deviceKey = "dev_" + "33334444555566667777888899990000";
  const museKey = "muse_" + "aaaabbbbccccddddeeeeffff00001111";
  await req("POST", "/v1/browser/device/register", {
    token: u1.accessToken,
    json: { deviceKey, museKey, readOnly: false, background: true },
  });
  const lease = crypto.randomUUID();
  await req("POST", "/browser/device/start", {
    token: deviceKey,
    json: { lease, account: "acc_abort", background: true, readOnly: false },
  });

  const ac = new AbortController();
  const firstPollP = req("POST", "/browser/device/poll", {
    token: deviceKey,
    json: { lease },
    signal: ac.signal,
  });
  await new Promise((r) => setTimeout(r, 15));
  ac.abort();
  await firstPollP;

  const readCall = req("POST", "/browser/mcp", {
    token: museKey,
    json: {
      jsonrpc: "2.0",
      id: 99,
      method: "tools/call",
      params: { name: "agentme_browser_read", arguments: {} },
    },
  });
  const reconnectPoll = await req("POST", "/browser/device/poll", {
    token: deviceKey,
    json: { lease },
  });
  assert.equal(reconnectPoll.status, 200);
  const reconnectBody = await reconnectPoll.json();
  assert.equal(reconnectBody.job.action, "read");

  await req("POST", "/browser/device/result", {
    token: deviceKey,
    json: { lease, id: reconnectBody.job.id, isError: false, text: "ok-after-abort" },
  });
  const out = await (await readCall).json();
  assert.equal(out.result.content[0].text, "ok-after-abort");
});
