const PBKDF2_ITERS = 100_000;
const SNAPSHOT_CHUNK_CHARS = 512 * 1024;
const BLOB_CHUNK_BYTES = 512 * 1024;
const MAX_EVENTS_BATCH = 200;
const MAX_EVENT_CIPHERTEXT_BYTES = 2 * 1024 * 1024;
const SHA256_HEX_RE = /^[a-f0-9]{64}$/;
const USERNAME_RE = /^[a-z0-9._@-]{3,64}$/;
const BROWSER_SHARE_IDLE_MS = 35_000;
const BROWSER_JOB_TOMBSTONE_MS = 300_000;

const CORS_HEADERS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, PUT, DELETE, HEAD, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Authorization, MCP-Protocol-Version, Mcp-Session-Id",
  "Access-Control-Expose-Headers": "Mcp-Session-Id",
};

const BASE_HEADERS = {
  ...CORS_HEADERS,
  "Cache-Control": "no-store",
  "X-Content-Type-Options": "nosniff",
  "Content-Type": "application/json; charset=utf-8",
};

function jsonResp(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: BASE_HEADERS,
  });
}

function jsonError(status, code, message) {
  return jsonResp(status, { error: code, message });
}

function parseRegisterMode(raw) {
  const val = String(raw || "").trim().toLowerCase();
  if (val === "true" || val === "1" || val === "yes" || val === "open") return "true";
  if (val === "false" || val === "0" || val === "no" || val === "closed") return "false";
  return "first_only";
}

function parsePositiveBound(raw, fallback) {
  const n = Number(raw);
  return Number.isFinite(n) && n >= 64 * 1024 ? Math.floor(n) : fallback;
}

function toBase64Url(bytes) {
  let bin = "";
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function fromBase64Url(str) {
  if (typeof str !== "string" || !str) return null;
  const padded = str.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((str.length + 3) % 4);
  try {
    const bin = atob(padded);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) {
      out[i] = bin.charCodeAt(i);
    }
    return out;
  } catch {
    return null;
  }
}

function constantTimeEqualBytes(a, b) {
  if (!(a instanceof Uint8Array) || !(b instanceof Uint8Array) || a.length !== b.length) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < a.length; i += 1) {
    diff |= a[i] ^ b[i];
  }
  return diff === 0;
}

function constantTimeEqualText(a, b) {
  const enc = new TextEncoder();
  return constantTimeEqualBytes(enc.encode(String(a || "")), enc.encode(String(b || "")));
}

async function sha256HexBytes(bytes) {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

async function sha256HexText(text) {
  return sha256HexBytes(new TextEncoder().encode(text));
}

async function derivePbkdf2(password, salt, iterations) {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(password),
    "PBKDF2",
    false,
    ["deriveBits"]
  );
  const bits = await crypto.subtle.deriveBits(
    { name: "PBKDF2", salt, iterations, hash: "SHA-256" },
    key,
    256
  );
  return new Uint8Array(bits);
}

async function hashPassword(password) {
  const salt = new Uint8Array(16);
  crypto.getRandomValues(salt);
  const derived = await derivePbkdf2(password, salt, PBKDF2_ITERS);
  return `v1$${PBKDF2_ITERS}$${toBase64Url(salt)}$${toBase64Url(derived)}`;
}

async function verifyPassword(password, encoded) {
  if (typeof encoded !== "string") return false;
  const parts = encoded.split("$");
  if (parts.length !== 4 || parts[0] !== "v1") return false;
  const iters = Number(parts[1]);
  if (!Number.isInteger(iters) || iters < 10_000 || iters > PBKDF2_ITERS) return false;
  const salt = fromBase64Url(parts[2]);
  const expected = fromBase64Url(parts[3]);
  if (!salt || !expected || expected.length !== 32) return false;
  const actual = await derivePbkdf2(password, salt, iters);
  return constantTimeEqualBytes(actual, expected);
}

function generateAccessToken() {
  const raw = new Uint8Array(32);
  crypto.getRandomValues(raw);
  return toBase64Url(raw);
}

function normalizeUsername(raw) {
  const clean = typeof raw === "string" ? raw.trim().toLowerCase() : "";
  if (clean.length < 3 || clean.length > 64) {
    return { err: jsonError(400, "invalid_username", "用户名需为 3~64 个字符") };
  }
  if (!USERNAME_RE.test(clean)) {
    return { err: jsonError(400, "invalid_username", "用户名仅支持字母、数字及 . _ - @") };
  }
  return { username: clean };
}

function validatePasswordInput(raw) {
  if (typeof raw !== "string") {
    return { err: jsonError(400, "invalid_password", "密码长度需在 6~256 个字符之间") };
  }
  const chars = Array.from(raw).length;
  if (chars < 6 || raw.length > 256) {
    return { err: jsonError(400, "invalid_password", "密码长度需在 6~256 个字符之间") };
  }
  return { password: raw };
}

function extractBearerToken(request, url) {
  const auth = request.headers.get("authorization") || "";
  const trimmed = auth.trim();
  if (trimmed.toLowerCase().startsWith("bearer ")) {
    const tok = trimmed.slice(7).trim();
    if (tok) return tok;
  }
  const qTok = (url.searchParams.get("token") || "").trim();
  return qTok || null;
}

async function readJsonBody(request, maxBytes) {
  let raw;
  try {
    raw = await request.text();
  } catch {
    return { err: jsonError(400, "bad_body", "读取请求体失败") };
  }
  if (raw.length > maxBytes) {
    return { err: jsonError(413, "payload_too_large", "请求体积超出服务端限制") };
  }
  try {
    const data = JSON.parse(raw);
    if (!data || typeof data !== "object" || Array.isArray(data)) {
      return { err: jsonError(400, "invalid_json", "JSON 格式无效") };
    }
    return { data };
  } catch {
    return { err: jsonError(400, "invalid_json", "JSON 解析失败") };
  }
}

export class SyncHubDO {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env || {};
    this.sql = ctx.storage.sql;
    this.schemaReady = false;
    this.browserShares = new Map();
    this.browserSharesLoaded = false;
  }

  ensureSchema() {
    if (this.schemaReady) return;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS users (
        id TEXT PRIMARY KEY,
        username TEXT UNIQUE NOT NULL,
        password_hash TEXT NOT NULL,
        created_at_ms INTEGER NOT NULL
      );

      CREATE TABLE IF NOT EXISTS devices (
        id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL,
        name TEXT NOT NULL,
        platform TEXT NOT NULL,
        token_hash TEXT UNIQUE NOT NULL,
        created_at_ms INTEGER NOT NULL,
        last_seen_ms INTEGER NOT NULL
      );

      CREATE INDEX IF NOT EXISTS idx_devices_user ON devices(user_id);

      CREATE TABLE IF NOT EXISTS snapshots (
        user_id TEXT PRIMARY KEY,
        revision INTEGER NOT NULL,
        size_bytes INTEGER NOT NULL,
        chunk_count INTEGER NOT NULL,
        updated_at_ms INTEGER NOT NULL
      );

      CREATE TABLE IF NOT EXISTS snapshot_chunks (
        user_id TEXT NOT NULL,
        chunk_index INTEGER NOT NULL,
        chunk_text TEXT NOT NULL,
        PRIMARY KEY(user_id, chunk_index)
      );

      CREATE TABLE IF NOT EXISTS events (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id TEXT NOT NULL,
        event_id TEXT NOT NULL,
        device_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        entity_id TEXT NOT NULL,
        ciphertext TEXT NOT NULL,
        created_at_ms INTEGER NOT NULL,
        UNIQUE(user_id, event_id)
      );

      CREATE INDEX IF NOT EXISTS idx_events_user_seq ON events(user_id, seq);

      CREATE TABLE IF NOT EXISTS blobs (
        user_id TEXT NOT NULL,
        sha256 TEXT NOT NULL,
        size_bytes INTEGER NOT NULL,
        chunk_count INTEGER NOT NULL,
        created_at_ms INTEGER NOT NULL,
        PRIMARY KEY(user_id, sha256)
      );

      CREATE TABLE IF NOT EXISTS blob_chunks (
        user_id TEXT NOT NULL,
        sha256 TEXT NOT NULL,
        chunk_index INTEGER NOT NULL,
        chunk_data BLOB NOT NULL,
        PRIMARY KEY(user_id, sha256, chunk_index)
      );

      CREATE TABLE IF NOT EXISTS browser_pairings (
        user_id TEXT PRIMARY KEY,
        device_key_hash TEXT UNIQUE NOT NULL,
        muse_key_hash TEXT UNIQUE NOT NULL,
        read_only INTEGER NOT NULL DEFAULT 1,
        background INTEGER NOT NULL DEFAULT 1,
        updated_at_ms INTEGER NOT NULL
      );

      CREATE TABLE IF NOT EXISTS browser_pairing_members (
        user_id TEXT NOT NULL,
        member_account TEXT NOT NULL,
        muse_key_hash TEXT NOT NULL UNIQUE,
        updated_at_ms INTEGER NOT NULL,
        PRIMARY KEY(user_id, member_account)
      );

      CREATE TABLE IF NOT EXISTS browser_share_slots (
        user_id TEXT PRIMARY KEY,
        lease_id TEXT NOT NULL,
        host_account TEXT NOT NULL,
        background INTEGER NOT NULL,
        read_only INTEGER NOT NULL,
        last_seen_ms INTEGER NOT NULL,
        updated_at_ms INTEGER NOT NULL
      );

      CREATE TABLE IF NOT EXISTS browser_share_jobs (
        user_id TEXT NOT NULL,
        job_id TEXT NOT NULL,
        rpc_key TEXT NOT NULL,
        job_json TEXT NOT NULL,
        state TEXT NOT NULL,
        created_at_ms INTEGER NOT NULL,
        updated_at_ms INTEGER NOT NULL,
        timed_out_at_ms INTEGER,
        result_is_error INTEGER,
        result_text TEXT,
        PRIMARY KEY(user_id, job_id),
        UNIQUE(user_id, rpc_key)
      );

      CREATE INDEX IF NOT EXISTS idx_browser_share_jobs_state
        ON browser_share_jobs(user_id, state, updated_at_ms);
    `);
    this.schemaReady = true;
  }

  getConfig() {
    const allowRegister = parseRegisterMode(this.env.ALLOW_REGISTER);
    const inviteCodeRaw =
      typeof this.env.INVITE_CODE === "string" ? this.env.INVITE_CODE.trim() : "";
    return {
      allowRegister,
      inviteCode: inviteCodeRaw || null,
      maxSnapshotBytes: parsePositiveBound(this.env.MAX_SNAPSHOT_BYTES, 16 * 1024 * 1024),
      maxBlobBytes: parsePositiveBound(this.env.MAX_BLOB_BYTES, 20 * 1024 * 1024),
    };
  }

  async authenticate(request, url) {
    const token = extractBearerToken(request, url);
    if (!token) {
      return { err: jsonError(401, "missing_token", "缺少访问令牌") };
    }
    const tokenHash = await sha256HexText(token);
    const rows = this.sql
      .exec(
        `SELECT d.id AS device_id, d.user_id AS user_id, u.username AS username
         FROM devices d
         JOIN users u ON u.id = d.user_id
         WHERE d.token_hash = ?`,
        tokenHash
      )
      .toArray();
    if (rows.length === 0) {
      return { err: jsonError(401, "invalid_token", "登录令牌已失效或设备已被下线") };
    }
    const row = rows[0];
    this.sql.exec("UPDATE devices SET last_seen_ms = ? WHERE id = ?", Date.now(), row.device_id);
    return {
      userId: String(row.user_id),
      username: String(row.username),
      deviceId: String(row.device_id),
    };
  }

  async createDeviceSession(userId, deviceName, platform) {
    const deviceId = crypto.randomUUID();
    const token = generateAccessToken();
    const tokenHash = await sha256HexText(token);
    const cleanName =
      typeof deviceName === "string" && deviceName.trim()
        ? Array.from(deviceName.trim()).slice(0, 80).join("")
        : "Diehao Client";
    const cleanPlatform =
      typeof platform === "string" && platform.trim()
        ? Array.from(platform.trim()).slice(0, 32).join("")
        : "unknown";
    const ts = Date.now();
    this.sql.exec(
      "INSERT INTO devices (id, user_id, name, platform, token_hash, created_at_ms, last_seen_ms) VALUES (?, ?, ?, ?, ?, ?, ?)",
      deviceId,
      userId,
      cleanName,
      cleanPlatform,
      tokenHash,
      ts,
      ts
    );
    return { deviceId, token };
  }

  broadcastUser(userId, excludeDeviceId, payloadText) {
    const sockets = this.ctx.getWebSockets(`user:${userId}`);
    for (const ws of sockets) {
      try {
        const meta = typeof ws.deserializeAttachment === "function" ? ws.deserializeAttachment() : null;
        if (excludeDeviceId && meta && meta.deviceId === excludeDeviceId) {
          continue;
        }
        ws.send(payloadText);
      } catch {
        // 忽略已断开连接的发送异常
      }
    }
  }

  disconnectDevice(deviceId) {
    const sockets = this.ctx.getWebSockets(`device:${deviceId}`);
    for (const ws of sockets) {
      try {
        ws.close(1000, "device_revoked");
      } catch {
        // 忽略已关闭连接
      }
    }
  }

  async webSocketMessage(ws, message) {
    if (typeof message !== "string") return;
    try {
      const parsed = JSON.parse(message);
      if (parsed && parsed.type === "ping") {
        ws.send(JSON.stringify({ type: "pong", ts: Date.now() }));
      }
    } catch {
      // 忽略无效心跳格式
    }
  }

  async webSocketClose(ws) {
    try {
      ws.close();
    } catch {
      // 忽略关闭异常
    }
  }

  async fetch(request) {
    this.ensureSchema();
    await this.restoreBrowserShares();

    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: BASE_HEADERS });
    }

    const url = new URL(request.url);
    const path = url.pathname.replace(/\/+$/, "") || "/";
    const method = request.method.toUpperCase();
    const cfg = this.getConfig();

    if (path === "/health" && method === "GET") {
      const row = this.sql.exec("SELECT EXISTS(SELECT 1 FROM users LIMIT 1) AS has_users").toArray()[0];
      const hasUsers = Boolean(row && Number(row.has_users) !== 0);
      const registrationOpen =
        cfg.allowRegister === "true"
          ? true
          : cfg.allowRegister === "false"
            ? false
            : !hasUsers;
      return jsonResp(200, {
        ok: true,
        version: "0.6.1-cf",
        allowRegister: cfg.allowRegister,
        registrationOpen,
        hasUsers,
        requiresInviteCode: Boolean(cfg.inviteCode),
      });
    }

    if (path === "/v1/auth/register" && method === "POST") {
      const parsed = await readJsonBody(request, 16 * 1024);
      if (parsed.err) return parsed.err;
      const body = parsed.data;
      const normUser = normalizeUsername(body.username);
      if (normUser.err) return normUser.err;
      const validPwd = validatePasswordInput(body.password);
      if (validPwd.err) return validPwd.err;

      if (cfg.inviteCode) {
        const provided = typeof body.inviteCode === "string" ? body.inviteCode.trim() : "";
        if (!constantTimeEqualText(provided, cfg.inviteCode)) {
          return jsonError(403, "invalid_invite_code", "注册邀请码无效");
        }
      }

      const pwdHash = await hashPassword(validPwd.password);
      const countRow = this.sql.exec("SELECT COUNT(*) AS cnt FROM users").toArray()[0];
      const userCount = Number(countRow?.cnt || 0);
      if (cfg.allowRegister === "false") {
        return jsonError(403, "register_disabled", "服务端已关闭注册");
      }
      if (cfg.allowRegister === "first_only" && userCount > 0) {
        return jsonError(403, "register_locked", "已存在管理员账号，服务端已自动关闭公开注册");
      }

      const existsRow = this.sql
        .exec("SELECT COUNT(*) AS cnt FROM users WHERE username = ?", normUser.username)
        .toArray()[0];
      if (Number(existsRow?.cnt || 0) > 0) {
        return jsonError(409, "username_taken", "用户名已存在");
      }

      const userId = crypto.randomUUID();
      this.sql.exec(
        "INSERT INTO users (id, username, password_hash, created_at_ms) VALUES (?, ?, ?, ?)",
        userId,
        normUser.username,
        pwdHash,
        Date.now()
      );
      const session = await this.createDeviceSession(userId, body.deviceName, body.platform);
      return jsonResp(200, {
        userId,
        username: normUser.username,
        deviceId: session.deviceId,
        accessToken: session.token,
      });
    }

    if (path === "/v1/auth/login" && method === "POST") {
      const parsed = await readJsonBody(request, 16 * 1024);
      if (parsed.err) return parsed.err;
      const body = parsed.data;
      const normUser = normalizeUsername(body.username);
      if (normUser.err) return normUser.err;
      const rows = this.sql
        .exec("SELECT id, password_hash FROM users WHERE username = ?", normUser.username)
        .toArray();
      if (rows.length === 0) {
        return jsonError(401, "invalid_credentials", "用户名或密码错误");
      }
      const user = rows[0];
      const pwdOk = await verifyPassword(
        typeof body.password === "string" ? body.password : "",
        String(user.password_hash)
      );
      if (!pwdOk) {
        return jsonError(401, "invalid_credentials", "用户名或密码错误");
      }
      const userId = String(user.id);
      const session = await this.createDeviceSession(userId, body.deviceName, body.platform);
      return jsonResp(200, {
        userId,
        username: normUser.username,
        deviceId: session.deviceId,
        accessToken: session.token,
      });
    }

    if (path === "/v1/auth/devices" && method === "GET") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const rows = this.sql
        .exec(
          "SELECT id, name, platform, created_at_ms, last_seen_ms FROM devices WHERE user_id = ? ORDER BY last_seen_ms DESC",
          auth.userId
        )
        .toArray();
      return jsonResp(200, {
        username: auth.username,
        devices: rows.map((r) => ({
          deviceId: String(r.id),
          deviceName: String(r.name),
          platform: String(r.platform),
          createdAtMs: Number(r.created_at_ms),
          lastSeenMs: Number(r.last_seen_ms),
          current: String(r.id) === auth.deviceId,
        })),
      });
    }

    if (path.startsWith("/v1/auth/devices/") && method === "DELETE") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      let targetId;
      try {
        targetId = decodeURIComponent(path.slice("/v1/auth/devices/".length)).trim();
      } catch (_err) {
        return jsonError(400, "invalid_device_id", "设备标识编码无效");
      }
      if (!targetId) {
        return jsonError(404, "device_not_found", "未找到目标设备");
      }
      const existing = this.sql
        .exec("SELECT id FROM devices WHERE id = ? AND user_id = ?", targetId, auth.userId)
        .toArray();
      if (existing.length === 0) {
        return jsonError(404, "device_not_found", "未找到目标设备");
      }
      this.sql.exec("DELETE FROM devices WHERE id = ? AND user_id = ?", targetId, auth.userId);
      this.disconnectDevice(targetId);
      return jsonResp(200, { ok: true, revokedDeviceId: targetId });
    }

    if (path === "/v1/auth/logout" && method === "POST") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      this.sql.exec("DELETE FROM devices WHERE id = ? AND user_id = ?", auth.deviceId, auth.userId);
      this.disconnectDevice(auth.deviceId);
      return jsonResp(200, { ok: true });
    }

    if (path === "/v1/snapshot" && method === "GET") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const metas = this.sql
        .exec(
          "SELECT revision, size_bytes, chunk_count, updated_at_ms FROM snapshots WHERE user_id = ?",
          auth.userId
        )
        .toArray();
      if (metas.length === 0) {
        return jsonResp(200, {
          exists: false,
          revision: 0,
          updatedAtMs: 0,
          sizeBytes: 0,
          payload: "",
        });
      }
      const meta = metas[0];
      const chunks = this.sql
        .exec(
          "SELECT chunk_text FROM snapshot_chunks WHERE user_id = ? ORDER BY chunk_index ASC",
          auth.userId
        )
        .toArray();
      const payload = chunks.map((c) => String(c.chunk_text)).join("");
      return jsonResp(200, {
        exists: true,
        revision: Number(meta.revision),
        updatedAtMs: Number(meta.updated_at_ms),
        sizeBytes: Number(meta.size_bytes),
        payload,
      });
    }

    if (path === "/v1/snapshot" && method === "PUT") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const parsed = await readJsonBody(request, cfg.maxSnapshotBytes + 1024 * 1024);
      if (parsed.err) return parsed.err;
      const body = parsed.data;
      const cleanPayload = typeof body.payload === "string" ? body.payload.trim() : "";
      if (!cleanPayload) {
        return jsonError(400, "empty_payload", "快照密文不能为空");
      }
      if (cleanPayload.length > cfg.maxSnapshotBytes) {
        return jsonError(413, "payload_too_large", "快照体积超出服务端限制");
      }

      const curRows = this.sql
        .exec("SELECT revision FROM snapshots WHERE user_id = ?", auth.userId)
        .toArray();
      const currentRev = curRows.length > 0 ? Number(curRows[0].revision) : 0;
      if (body.expectedRevision !== undefined && body.expectedRevision !== null) {
        const expRev = Number(body.expectedRevision);
        if (expRev !== currentRev) {
          return jsonResp(409, {
            error: "revision_conflict",
            message: "云端快照已被其他设备更新，请先拉取合并后重试",
            currentRevision: currentRev,
          });
        }
      }

      const nextRev = currentRev + 1;
      const updatedAtMs = Date.now();
      const chunkCount = Math.ceil(cleanPayload.length / SNAPSHOT_CHUNK_CHARS);

      this.ctx.storage.transactionSync(() => {
        this.sql.exec("DELETE FROM snapshot_chunks WHERE user_id = ?", auth.userId);
        for (let i = 0; i < chunkCount; i += 1) {
          const slice = cleanPayload.slice(i * SNAPSHOT_CHUNK_CHARS, (i + 1) * SNAPSHOT_CHUNK_CHARS);
          this.sql.exec(
            "INSERT INTO snapshot_chunks (user_id, chunk_index, chunk_text) VALUES (?, ?, ?)",
            auth.userId,
            i,
            slice
          );
        }
        this.sql.exec(
          `INSERT INTO snapshots (user_id, revision, size_bytes, chunk_count, updated_at_ms)
           VALUES (?, ?, ?, ?, ?)
           ON CONFLICT(user_id) DO UPDATE SET
             revision = excluded.revision,
             size_bytes = excluded.size_bytes,
             chunk_count = excluded.chunk_count,
             updated_at_ms = excluded.updated_at_ms`,
          auth.userId,
          nextRev,
          cleanPayload.length,
          chunkCount,
          updatedAtMs
        );
      });

      this.broadcastUser(
        auth.userId,
        auth.deviceId,
        JSON.stringify({
          type: "snapshot_updated",
          revision: nextRev,
          updatedAtMs,
          sourceDeviceId: auth.deviceId,
        })
      );

      return jsonResp(200, {
        ok: true,
        revision: nextRev,
        updatedAtMs,
        sizeBytes: cleanPayload.length,
      });
    }

    if (path === "/v1/events" && method === "POST") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const parsed = await readJsonBody(request, 16 * 1024 * 1024);
      if (parsed.err) return parsed.err;
      const items = parsed.data.events;
      if (!Array.isArray(items) || items.length === 0) {
        return jsonError(400, "empty_events", "事件列表不能为空");
      }
      if (items.length > MAX_EVENTS_BATCH) {
        return jsonError(400, "too_many_events", "单次最多提交 200 条增量事件");
      }
      const cleanItems = [];
      for (const ev of items) {
        const eventId = typeof ev?.eventId === "string" ? ev.eventId.trim() : "";
        const kind = typeof ev?.kind === "string" ? ev.kind.trim() : "";
        const entityId = typeof ev?.entityId === "string" ? ev.entityId.trim() : "";
        const ciphertext = typeof ev?.ciphertext === "string" ? ev.ciphertext.trim() : "";
        if (
          !eventId ||
          eventId.length > 128 ||
          !kind ||
          kind.length > 64 ||
          !entityId ||
          entityId.length > 192 ||
          !ciphertext ||
          ciphertext.length > MAX_EVENT_CIPHERTEXT_BYTES
        ) {
          return jsonError(400, "invalid_event", "事件字段无效或超出大小限制");
        }
        cleanItems.push({ eventId, kind, entityId, ciphertext });
      }

      const ts = Date.now();
      const insertedEvents = [];
      let latestSeq = 0;

      this.ctx.storage.transactionSync(() => {
        for (const ev of cleanItems) {
          const dup = this.sql
            .exec("SELECT 1 FROM events WHERE user_id = ? AND event_id = ?", auth.userId, ev.eventId)
            .toArray();
          if (dup.length > 0) {
            continue;
          }
          this.sql.exec(
            "INSERT INTO events (user_id, event_id, device_id, kind, entity_id, ciphertext, created_at_ms) VALUES (?, ?, ?, ?, ?, ?, ?)",
            auth.userId,
            ev.eventId,
            auth.deviceId,
            ev.kind,
            ev.entityId,
            ev.ciphertext,
            ts
          );
          const seqRow = this.sql.exec("SELECT last_insert_rowid() AS seq").toArray()[0];
          insertedEvents.push({
            seq: Number(seqRow.seq),
            eventId: ev.eventId,
            deviceId: auth.deviceId,
            kind: ev.kind,
            entityId: ev.entityId,
            ciphertext: ev.ciphertext,
            createdAtMs: ts,
          });
        }
        const seqRow = this.sql
          .exec("SELECT COALESCE(MAX(seq), 0) AS latest_seq FROM events WHERE user_id = ?", auth.userId)
          .toArray()[0];
        latestSeq = Number(seqRow?.latest_seq || 0);
      });

      if (insertedEvents.length > 0) {
        this.broadcastUser(
          auth.userId,
          auth.deviceId,
          JSON.stringify({
            type: "events",
            latestSeq,
            sourceDeviceId: auth.deviceId,
            events: insertedEvents,
          })
        );
      }

      return jsonResp(200, {
        accepted: insertedEvents.length,
        latestSeq,
      });
    }

    if (path === "/v1/events" && method === "GET") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const sinceRaw = Number(url.searchParams.get("since") || "0");
      const since = Number.isFinite(sinceRaw) && sinceRaw > 0 ? Math.floor(sinceRaw) : 0;
      const limitRaw = Number(url.searchParams.get("limit") || "100");
      const limit = Number.isFinite(limitRaw)
        ? Math.min(200, Math.max(1, Math.floor(limitRaw)))
        : 100;

      const latestRow = this.sql
        .exec("SELECT COALESCE(MAX(seq), 0) AS latest_seq FROM events WHERE user_id = ?", auth.userId)
        .toArray()[0];
      const latestSeq = Number(latestRow?.latest_seq || 0);

      const rows = this.sql
        .exec(
          "SELECT seq, event_id, device_id, kind, entity_id, ciphertext, created_at_ms FROM events WHERE user_id = ? AND seq > ? ORDER BY seq ASC LIMIT ?",
          auth.userId,
          since,
          limit + 1
        )
        .toArray();
      const hasMore = rows.length > limit;
      const slice = hasMore ? rows.slice(0, limit) : rows;
      return jsonResp(200, {
        latestSeq,
        hasMore,
        events: slice.map((r) => ({
          seq: Number(r.seq),
          eventId: String(r.event_id),
          deviceId: String(r.device_id),
          kind: String(r.kind),
          entityId: String(r.entity_id),
          ciphertext: String(r.ciphertext),
          createdAtMs: Number(r.created_at_ms),
        })),
      });
    }

    if (path === "/v1/ws" && method === "GET") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const upgrade = (request.headers.get("upgrade") || "").toLowerCase();
      if (upgrade !== "websocket") {
        return jsonError(426, "upgrade_required", "Expected WebSocket upgrade");
      }

      const seqRow = this.sql
        .exec("SELECT COALESCE(MAX(seq), 0) AS latest_seq FROM events WHERE user_id = ?", auth.userId)
        .toArray()[0];
      const snapRow = this.sql
        .exec("SELECT revision FROM snapshots WHERE user_id = ?", auth.userId)
        .toArray()[0];
      const latestSeq = Number(seqRow?.latest_seq || 0);
      const snapshotRevision = Number(snapRow?.revision || 0);

      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      this.ctx.acceptWebSocket(server, [`user:${auth.userId}`, `device:${auth.deviceId}`]);
      server.serializeAttachment({ userId: auth.userId, deviceId: auth.deviceId });
      server.send(
        JSON.stringify({
          type: "welcome",
          deviceId: auth.deviceId,
          latestSeq,
          snapshotRevision,
        })
      );

      return new Response(null, { status: 101, webSocket: client });
    }

    if (path.startsWith("/v1/blobs/")) {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      let sha256;
      try {
        sha256 = decodeURIComponent(path.slice("/v1/blobs/".length)).trim().toLowerCase();
      } catch (_err) {
        return jsonError(400, "invalid_sha256", "Blob 标识必须为 64 位小写十六进制 SHA-256");
      }
      if (!SHA256_HEX_RE.test(sha256)) {
        return jsonError(400, "invalid_sha256", "Blob 标识必须为 64 位小写十六进制 SHA-256");
      }

      if (method === "HEAD") {
        const rows = this.sql
          .exec("SELECT size_bytes FROM blobs WHERE user_id = ? AND sha256 = ?", auth.userId, sha256)
          .toArray();
        return new Response(null, { status: rows.length > 0 ? 200 : 404, headers: CORS_HEADERS });
      }

      if (method === "PUT") {
        const bytes = new Uint8Array(await request.arrayBuffer());
        if (bytes.length === 0) {
          return jsonError(400, "empty_blob", "Blob 内容不能为空");
        }
        if (bytes.length > cfg.maxBlobBytes) {
          return jsonError(413, "blob_too_large", "Blob 超出体积限制");
        }
        const actual = await sha256HexBytes(bytes);
        if (actual !== sha256) {
          return jsonError(400, "sha256_mismatch", "内容 SHA-256 与路径不一致");
        }
        const exists = this.sql
          .exec("SELECT 1 FROM blobs WHERE user_id = ? AND sha256 = ?", auth.userId, sha256)
          .toArray();
        if (exists.length === 0) {
          const chunkCount = Math.ceil(bytes.length / BLOB_CHUNK_BYTES);
          const ts = Date.now();
          this.ctx.storage.transactionSync(() => {
            this.sql.exec(
              "DELETE FROM blob_chunks WHERE user_id = ? AND sha256 = ?",
              auth.userId,
              sha256
            );
            for (let i = 0; i < chunkCount; i += 1) {
              const part = bytes.subarray(i * BLOB_CHUNK_BYTES, (i + 1) * BLOB_CHUNK_BYTES);
              this.sql.exec(
                "INSERT INTO blob_chunks (user_id, sha256, chunk_index, chunk_data) VALUES (?, ?, ?, ?)",
                auth.userId,
                sha256,
                i,
                part
              );
            }
            this.sql.exec(
              "INSERT OR IGNORE INTO blobs (user_id, sha256, size_bytes, chunk_count, created_at_ms) VALUES (?, ?, ?, ?, ?)",
              auth.userId,
              sha256,
              bytes.length,
              chunkCount,
              ts
            );
          });
        }
        return jsonResp(200, { ok: true, sha256, sizeBytes: bytes.length });
      }

      if (method === "GET") {
        const metas = this.sql
          .exec(
            "SELECT size_bytes FROM blobs WHERE user_id = ? AND sha256 = ?",
            auth.userId,
            sha256
          )
          .toArray();
        if (metas.length === 0) {
          return jsonError(404, "blob_not_found", "未找到目标 Blob");
        }
        const totalSize = Number(metas[0].size_bytes);
        const rows = this.sql
          .exec(
            "SELECT chunk_data FROM blob_chunks WHERE user_id = ? AND sha256 = ? ORDER BY chunk_index ASC",
            auth.userId,
            sha256
          )
          .toArray();
        const out = new Uint8Array(totalSize);
        let offset = 0;
        for (const r of rows) {
          const part = new Uint8Array(r.chunk_data);
          out.set(part, offset);
          offset += part.length;
        }
        return new Response(out, {
          status: 200,
          headers: {
            ...CORS_HEADERS,
            "Cache-Control": "no-store",
            "X-Content-Type-Options": "nosniff",
            "Content-Type": "application/octet-stream",
          },
        });
      }
    }

    if (path === "/v1/browser/device/register" && method === "POST") {
      const auth = await this.authenticate(request, url);
      if (auth.err) return auth.err;
      const parsed = await readJsonBody(request, 32 * 1024);
      if (parsed.err) return parsed.err;
      const devKey = typeof parsed.data.deviceKey === "string" ? parsed.data.deviceKey.trim() : "";
      const museKey = typeof parsed.data.museKey === "string" ? parsed.data.museKey.trim() : "";
      const keyOk = (k) => /^[a-zA-Z0-9_-]{32,160}$/.test(k);
      const callerOk = (a) => typeof a === "string" && /^[a-zA-Z0-9_-]{1,80}$/.test(a.trim());
      if (!keyOk(devKey) || !keyOk(museKey) || constantTimeEqualText(devKey, museKey)) {
        return jsonError(400, "invalid_keys", "deviceKey 与 museKey 须为不同的 32~160 位 URL 安全密钥");
      }
      const museHash = await sha256HexText(museKey);
      const memberRows = [];
      if (Array.isArray(parsed.data.members)) {
        const seenAcc = new Set();
        const seenKeys = new Set([museHash]);
        for (const m of parsed.data.members) {
          const acc = m && typeof m.account === "string" ? m.account.trim() : "";
          const mk = m && typeof m.museKey === "string" ? m.museKey.trim() : "";
          if (!callerOk(acc)) {
            return jsonError(400, "invalid_member", "成员账号标识格式无效");
          }
          if (!keyOk(mk) || constantTimeEqualText(devKey, mk)) {
            return jsonError(400, "invalid_keys", "成员 museKey 格式无效");
          }
          const mh = await sha256HexText(mk);
          if (seenAcc.has(acc) || seenKeys.has(mh)) {
            return jsonError(400, "duplicate_member", "配对成员账号和密钥不可重复");
          }
          seenAcc.add(acc);
          seenKeys.add(mh);
          memberRows.push({ account: acc, museHash: mh });
        }
      } else if (typeof parsed.data.account === "string" && parsed.data.account.trim()) {
        const acc = parsed.data.account.trim();
        if (!callerOk(acc)) {
          return jsonError(400, "invalid_member", "成员账号标识格式无效");
        }
        memberRows.push({ account: acc, museHash: await sha256HexText(museKey) });
      }
      const readOnly = parsed.data.readOnly !== false;
      const background = parsed.data.background !== false;
      const devHash = await sha256HexText(devKey);
      const allHashes = [devHash, museHash, ...memberRows.map((m) => m.museHash)];
      for (const h of allHashes) {
        const c1 = this.sql
          .exec(
            "SELECT user_id FROM browser_pairings WHERE (device_key_hash = ? OR muse_key_hash = ?) AND user_id != ? LIMIT 1",
            h,
            h,
            auth.userId
          )
          .toArray();
        const c2 = this.sql
          .exec(
            "SELECT user_id FROM browser_pairing_members WHERE muse_key_hash = ? AND user_id != ? LIMIT 1",
            h,
            auth.userId
          )
          .toArray();
        if (c1.length > 0 || c2.length > 0) {
          return jsonError(409, "pairing_conflict", "密钥已被其他配对占用，请重新生成密钥后再试");
        }
      }
      const nowMs = Date.now();
      try {
        this.ctx.storage.transactionSync(() => {
          this.sql.exec("DELETE FROM browser_pairing_members WHERE user_id = ?", auth.userId);
          this.sql.exec("DELETE FROM browser_pairings WHERE user_id = ?", auth.userId);
          this.sql.exec(
            "INSERT INTO browser_pairings (user_id, device_key_hash, muse_key_hash, read_only, background, updated_at_ms) VALUES (?, ?, ?, ?, ?, ?)",
            auth.userId,
            devHash,
            museHash,
            readOnly ? 1 : 0,
            background ? 1 : 0,
            nowMs
          );
          for (const m of memberRows) {
            this.sql.exec(
              "INSERT INTO browser_pairing_members (user_id, member_account, muse_key_hash, updated_at_ms) VALUES (?, ?, ?, ?)",
              auth.userId,
              m.account,
              m.museHash,
              nowMs
            );
          }
        });
      } catch (_err) {
        return jsonError(409, "pairing_conflict", "保存浏览器插件配对信息失败");
      }
      const prevSlot = this.browserShares.get(auth.userId);
      if (prevSlot) {
        this.closeBrowserShareSlot(prevSlot);
        this.browserShares.delete(auth.userId);
      }
      this.deletePersistedBrowserShare(auth.userId);
      return jsonResp(200, { ok: true, readOnly, background });
    }

    if (
      path.startsWith("/browser/device/") ||
      path === "/browser/mcp" ||
      path === "/mcp" ||
      path.startsWith("/browser/mcp/") ||
      path.startsWith("/mcp/")
    ) {
      return this.handleBrowserRelayRequest(request, path, method);
    }

    return jsonError(404, "not_found", "未知接口路径");
  }

  async restoreBrowserShares() {
    if (this.browserSharesLoaded) return;
    this.ensureSchema();
    const now = Date.now();
    const rows = this.sql
      .exec(
        "SELECT user_id, lease_id, host_account, background, read_only, last_seen_ms FROM browser_share_slots"
      )
      .toArray();
    for (const row of rows) {
      const userId = String(row.user_id);
      const lastSeenMs = Number(row.last_seen_ms || 0);
      if (!Number.isFinite(lastSeenMs) || now - lastSeenMs > BROWSER_SHARE_IDLE_MS) {
        this.deletePersistedBrowserShare(userId);
        continue;
      }
      const slot = {
        userId,
        leaseId: String(row.lease_id),
        hostAccount: String(row.host_account),
        background: Number(row.background) !== 0,
        readOnly: Number(row.read_only) !== 0,
        lastSeenMs,
        inFlight: new Map(),
        queue: [],
        pollResolve: null,
        pollJobsOnly: false,
        restored: true,
      };
      const jobs = this.sql
        .exec(
          "SELECT job_id, rpc_key, job_json, state, timed_out_at_ms, updated_at_ms FROM browser_share_jobs WHERE user_id = ? ORDER BY created_at_ms ASC",
          userId
        )
        .toArray();
      for (const rowJob of jobs) {
        if (rowJob.state === "queued" || rowJob.state === "done") {
          // A request body or result may contain page text or user input. Do not
          // replay or retain it after a Durable Object restart.
          this.deletePersistedBrowserJob({ userId }, rowJob.job_id);
          continue;
        }
        let job;
        try {
          job = JSON.parse(String(rowJob.job_json));
        } catch {
          this.sql.exec("DELETE FROM browser_share_jobs WHERE user_id = ? AND job_id = ?", userId, rowJob.job_id);
          continue;
        }
        if (!job || typeof job !== "object" || String(job.id) !== String(rowJob.job_id)) {
          this.sql.exec("DELETE FROM browser_share_jobs WHERE user_id = ? AND job_id = ?", userId, rowJob.job_id);
          continue;
        }
        const safeJob = {
          id: String(job.id),
          action: typeof job.action === "string" ? job.action : "",
          account: typeof job.account === "string" ? job.account : "",
          args: {},
        };
        this.sql.exec(
          "UPDATE browser_share_jobs SET rpc_key = ?, job_json = ?, result_is_error = NULL, result_text = NULL WHERE user_id = ? AND job_id = ?",
          safeJob.id,
          JSON.stringify(safeJob),
          userId,
          rowJob.job_id
        );
        if (rowJob.state === "inflight" || rowJob.state === "timed_out") {
          slot.inFlight.set(String(rowJob.job_id), {
            job: safeJob,
            rpcKey: null,
            resolve: null,
            timedOutAtMs:
              rowJob.state === "timed_out" && rowJob.timed_out_at_ms != null
                ? Number(rowJob.timed_out_at_ms)
                : now,
            restored: true,
          });
        } else {
          this.deletePersistedBrowserJob({ userId }, rowJob.job_id);
        }
      }
      this.browserShares.set(userId, slot);
    }
    this.browserSharesLoaded = true;
  }

  persistBrowserShareSlot(slot) {
    if (!slot || !slot.userId) return;
    this.sql.exec(
      `INSERT OR REPLACE INTO browser_share_slots
       (user_id, lease_id, host_account, background, read_only, last_seen_ms, updated_at_ms)
       VALUES (?, ?, ?, ?, ?, ?, ?)`,
      slot.userId,
      slot.leaseId,
      slot.hostAccount,
      slot.background ? 1 : 0,
      slot.readOnly ? 1 : 0,
      slot.lastSeenMs,
      Date.now()
    );
  }

  deletePersistedBrowserShare(userId) {
    this.ctx.storage.transactionSync(() => {
      this.sql.exec("DELETE FROM browser_share_jobs WHERE user_id = ?", userId);
      this.sql.exec("DELETE FROM browser_share_slots WHERE user_id = ?", userId);
    });
  }

  persistBrowserJob(slot, call, state, extra = {}) {
    if (!slot?.userId || !this.sql || !call?.job) return;
    const persistedJob = {
      id: String(call.job.id),
      action: typeof call.job.action === "string" ? call.job.action : "",
      account: typeof call.job.account === "string" ? call.job.account : "",
      args: {},
    };
    this.sql.exec(
      `INSERT OR REPLACE INTO browser_share_jobs
       (user_id, job_id, rpc_key, job_json, state, created_at_ms, updated_at_ms, timed_out_at_ms, result_is_error, result_text)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      slot.userId,
      call.job.id,
      call.rpcKey || call.job.id,
      JSON.stringify(persistedJob),
      state,
      call.createdAtMs || Date.now(),
      Date.now(),
      extra.timedOutAtMs ?? null,
      null,
      null
    );
  }

  deletePersistedBrowserJob(slot, jobId) {
    if (!slot?.userId || !jobId) return;
    this.sql.exec("DELETE FROM browser_share_jobs WHERE user_id = ? AND job_id = ?", slot.userId, jobId);
  }

  pruneBrowserInFlight(slot, now = Date.now()) {
    if (!slot || !slot.inFlight) return;
    const tombstones = [];
    for (const [id, entry] of slot.inFlight.entries()) {
      if (entry.timedOutAtMs != null) {
        if (now - entry.timedOutAtMs > BROWSER_JOB_TOMBSTONE_MS) {
          slot.inFlight.delete(id);
          this.deletePersistedBrowserJob(slot, id);
        } else {
          tombstones.push([id, entry.timedOutAtMs]);
        }
      }
    }
    if (tombstones.length > 128) {
      tombstones.sort((a, b) => a[1] - b[1]);
      const excess = tombstones.length - 128;
      for (let i = 0; i < excess; i += 1) {
        const jobId = tombstones[i][0];
        slot.inFlight.delete(jobId);
        this.deletePersistedBrowserJob(slot, jobId);
      }
    }
  }

  closeBrowserShareSlot(slot) {
    if (!slot) return;
    const msg = "AgentMe desktop disconnected or stopped sharing.";
    if (slot.inFlight) {
      for (const call of slot.inFlight.values()) {
        if (typeof call.resolve === "function") {
          call.resolve({ isError: true, text: msg });
        }
      }
      slot.inFlight.clear();
    }
    while (slot.queue.length > 0) {
      const call = slot.queue.shift();
      if (typeof call?.resolve === "function") {
        call.resolve({ isError: true, text: msg });
      }
    }
    if (slot.pollResolve) {
      slot.pollResolve([]);
      slot.pollResolve = null;
    }
  }

  drainQueuedBrowserJobs(slot, jobsOnly = false) {
    this.pruneBrowserInFlight(slot, Date.now());
    const batch = [];
    // Include the duplicate first job needed by legacy desktops in the wire budget.
    const encoder = new TextEncoder();
    let bytes = jobsOnly ? '{"jobs":[]}'.length : '{"jobs":[],"job":}'.length;
    let taken = 0;
    for (const call of slot.queue) {
      const size = encoder.encode(JSON.stringify(call.job)).length;
      const cost = size + (batch.length ? 1 : jobsOnly ? 0 : size);
      if (bytes + cost > 32 * 1024) {
        if (batch.length) break;
        if (typeof call.resolve === "function") {
          call.resolve({ isError: true, text: "Browser command exceeds the device response limit." });
        }
        this.deletePersistedBrowserJob(slot, call.job.id);
        taken++;
        continue;
      }
      bytes += cost;
      taken++;
      slot.inFlight.set(call.job.id, {
        job: call.job,
        rpcKey: call.rpcKey,
        resolve: call.resolve,
        timedOutAtMs: null,
        restored: call.restored === true,
      });
      this.persistBrowserJob(slot, call, "inflight");
      batch.push(call.job);
    }
    slot.queue.splice(0, taken);
    return batch;
  }

  wakeBrowserShareSlot(slot) {
    if (slot && slot.pollResolve && slot.queue.length > 0) {
      const resolve = slot.pollResolve;
      slot.pollResolve = null;
      resolve(this.drainQueuedBrowserJobs(slot, slot.pollJobsOnly));
    }
  }

  waitForBrowserJob(slot, call, timeoutMs) {
    return new Promise((resolve) => {
      let settled = false;
      const finish = (outcome) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        resolve(outcome);
      };
      const timer = setTimeout(() => {
        const idx = slot.queue.indexOf(call);
        if (idx >= 0) {
          slot.queue.splice(idx, 1);
          this.deletePersistedBrowserJob(slot, call.job.id);
        } else {
          const inflightEntry = slot.inFlight.get(call.job.id);
          if (inflightEntry) {
            inflightEntry.resolve = null;
            inflightEntry.timedOutAtMs = Date.now();
            this.persistBrowserJob(slot, inflightEntry, "timed_out", {
              timedOutAtMs: inflightEntry.timedOutAtMs,
            });
          }
        }
        this.pruneBrowserInFlight(slot, Date.now());
        finish({ isError: true, text: "Call timed out. Read the tab before retrying." });
      }, timeoutMs);
      call.resolve = finish;
      call.timer = timer;
    });
  }

  async handleBrowserRelayRequest(request, path, method) {
    if (method !== "POST") {
      return jsonResp(405, { error: "method_not_allowed" });
    }
    let pathCaller = null;
    if (path.startsWith("/browser/mcp/") || path.startsWith("/mcp/")) {
      const rest = (path.startsWith("/browser/mcp/")
        ? path.slice("/browser/mcp/".length)
        : path.slice("/mcp/".length)
      ).replace(/\/+$/, "");
      if (!/^[A-Za-z0-9_-]{1,80}$/.test(rest)) {
        return jsonError(400, "invalid_caller", "调用方标识格式无效");
      }
      pathCaller = rest;
    }
    const isDevice = path.startsWith("/browser/device/");
    const authHeader = request.headers.get("authorization") || "";
    const m = /^Bearer\s+([\w-]{32,160})$/.exec(authHeader.trim());
    if (!m) {
      return new Response(JSON.stringify({ error: "unauthorized" }), {
        status: 401,
        headers: { ...BASE_HEADERS, "WWW-Authenticate": 'Bearer realm="AgentMe browser"' },
      });
    }
    const hash = await sha256HexText(m[1]);
    let pairing = null;
    if (!isDevice) {
      const mRows = this.sql
        .exec(
          "SELECT p.user_id, p.read_only, p.background, m.member_account FROM browser_pairing_members m JOIN browser_pairings p ON p.user_id = m.user_id WHERE m.muse_key_hash = ?",
          hash
        )
        .toArray();
      if (mRows.length > 0) {
        pairing = {
          userId: String(mRows[0].user_id),
          readOnly: Number(mRows[0].read_only) !== 0,
          background: Number(mRows[0].background) !== 0,
          memberAccount: String(mRows[0].member_account),
        };
      }
    }
    if (!pairing) {
      const col = isDevice ? "device_key_hash" : "muse_key_hash";
      const rows = this.sql
        .exec(`SELECT user_id, read_only, background FROM browser_pairings WHERE ${col} = ?`, hash)
        .toArray();
      if (rows.length > 0) {
        pairing = {
          userId: String(rows[0].user_id),
          readOnly: Number(rows[0].read_only) !== 0,
          background: Number(rows[0].background) !== 0,
          memberAccount: null,
        };
      }
    }
    if (!pairing) {
      return new Response(JSON.stringify({ error: "unauthorized" }), {
        status: 401,
        headers: { ...BASE_HEADERS, "WWW-Authenticate": 'Bearer realm="AgentMe browser"' },
      });
    }
    const parsed = await readJsonBody(request, 96 * 1024);
    if (parsed.err) return parsed.err;
    const body = parsed.data;
    const now = Date.now();
    const existing = this.browserShares.get(pairing.userId);
    if (existing && now - existing.lastSeenMs > BROWSER_SHARE_IDLE_MS) {
      this.closeBrowserShareSlot(existing);
      this.browserShares.delete(pairing.userId);
      this.deletePersistedBrowserShare(pairing.userId);
    }

    if (isDevice) {
      const lease = typeof body.lease === "string" ? body.lease : "";
      if (!/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(lease)) {
        return jsonError(400, "invalid_lease", "缺少有效的 lease");
      }
      if (path === "/browser/device/start") {
        const requestedBackground =
          typeof body.background === "boolean" ? body.background : pairing.background;
        const requestedReadOnly =
          typeof body.readOnly === "boolean" ? body.readOnly : pairing.readOnly;
        if (requestedBackground && !pairing.background) {
          return jsonError(403, "pairing_policy", "当前浏览器配对未授权后台共享");
        }
        if (!requestedReadOnly && pairing.readOnly) {
          return jsonError(403, "pairing_policy", "当前浏览器配对仅允许只读操作");
        }
        const prev = this.browserShares.get(pairing.userId);
        if (prev && prev.leaseId !== lease) {
          this.closeBrowserShareSlot(prev);
          this.browserShares.delete(pairing.userId);
          this.deletePersistedBrowserShare(pairing.userId);
        }
        let slot = this.browserShares.get(pairing.userId);
        if (!slot) {
          slot = {
            userId: pairing.userId,
            leaseId: lease,
            hostAccount: typeof body.account === "string" ? body.account : pairing.userId,
            background: requestedBackground,
            readOnly: requestedReadOnly,
            lastSeenMs: now,
            inFlight: new Map(),
            queue: [],
            pollResolve: null,
          };
        } else {
          if (typeof body.account === "string") slot.hostAccount = body.account;
          slot.background = requestedBackground;
          slot.readOnly = requestedReadOnly;
        }
        slot.lastSeenMs = now;
        this.browserShares.set(pairing.userId, slot);
        this.persistBrowserShareSlot(slot);
        const regMembers = this.sql
          .exec(
            "SELECT member_account FROM browser_pairing_members WHERE user_id = ? ORDER BY updated_at_ms ASC, member_account ASC",
            pairing.userId
          )
          .toArray()
          .map((r) => String(r.member_account));
        const members = regMembers.slice();
        if (members.length === 0) {
          members.push(slot.hostAccount);
        } else if (!members.includes(slot.hostAccount)) {
          members.unshift(slot.hostAccount);
        }
        return jsonResp(200, {
          ok: true,
          members,
        });
      }
      const slot = this.browserShares.get(pairing.userId);
      if (!slot || slot.leaseId !== lease) {
        return jsonResp(410, { error: "share_ended" });
      }
      slot.lastSeenMs = now;
      if (path === "/browser/device/stop") {
        this.browserShares.delete(pairing.userId);
        this.closeBrowserShareSlot(slot);
        this.deletePersistedBrowserShare(pairing.userId);
        return jsonResp(200, { ok: true });
      }
      if (path === "/browser/device/poll") {
        this.persistBrowserShareSlot(slot);
        if (slot.pollResolve) return jsonResp(409, { error: "poll_conflict" });
        if (request.signal?.aborted) {
          return jsonResp(200, body.jobsOnly === true ? { jobs: [] } : { jobs: [], job: null });
        }
        if (slot.queue.length > 0) {
          const jobs = this.drainQueuedBrowserJobs(slot, body.jobsOnly === true);
          return jsonResp(200, body.jobsOnly === true ? { jobs } : { jobs, job: jobs[0] ?? null });
        }
        const jobs = await new Promise((resolve) => {
          let timer = null;
          const onAbort = () => {
            if (slot.pollResolve === done) slot.pollResolve = null;
            done([]);
          };
          const done = (val) => {
            if (timer !== null) {
              clearTimeout(timer);
              timer = null;
            }
            request.signal?.removeEventListener("abort", onAbort);
            resolve(Array.isArray(val) ? val : []);
          };
          timer = setTimeout(() => {
            if (slot.pollResolve === done) slot.pollResolve = null;
            done([]);
          }, 10_000);
          request.signal?.addEventListener("abort", onAbort, { once: true });
          slot.pollJobsOnly = body.jobsOnly === true;
          slot.pollResolve = done;
          this.wakeBrowserShareSlot(slot);
        });
        return jsonResp(200, body.jobsOnly === true ? { jobs } : { jobs, job: jobs[0] ?? null });
      }
      if (path === "/browser/device/result") {
        this.pruneBrowserInFlight(slot, now);
        if (typeof body.id !== "string" || !slot.inFlight.has(body.id)) {
          return jsonResp(409, { error: "stale_result" });
        }
        if (typeof body.isError !== "boolean" || typeof body.text !== "string") {
          return jsonError(400, "invalid_result", "结果格式无效");
        }
        const finished = slot.inFlight.get(body.id);
        slot.inFlight.delete(body.id);
        if (typeof finished.resolve === "function") {
          this.deletePersistedBrowserJob(slot, body.id);
          finished.resolve({ isError: body.isError, text: body.text });
          this.wakeBrowserShareSlot(slot);
          return jsonResp(200, { ok: true });
        }
        this.deletePersistedBrowserJob(slot, body.id);
        this.wakeBrowserShareSlot(slot);
        return jsonResp(200, { ok: true, late: true });
      }
      return jsonError(404, "not_found", "未知设备路径");
    }

    // MCP endpoint (/browser/mcp or /mcp)
    const protocols = ["2025-11-25", "2025-06-18", "2025-03-26"];
    const protoHeader = request.headers.get("mcp-protocol-version");
    if (protoHeader && !protocols.includes(protoHeader)) {
      return jsonResp(400, { error: "unsupported_protocol_version" });
    }
    const rpcMethod = typeof body.method === "string" ? body.method : "";
    if (body.jsonrpc !== "2.0" || !rpcMethod) {
      return jsonResp(400, { error: "invalid_jsonrpc" });
    }
    if (body.id === undefined && rpcMethod.startsWith("notifications/")) {
      return new Response(null, { status: 202, headers: BASE_HEADERS });
    }
    if (typeof body.id !== "number" && typeof body.id !== "string") {
      return jsonResp(400, { error: "missing_id" });
    }
    const rpcId = body.id;
    const params = body.params && typeof body.params === "object" ? body.params : {};
    const reply = (result, extraHeaders = null) =>
      new Response(JSON.stringify({ jsonrpc: "2.0", id: rpcId, result }), {
        status: 200,
        headers: extraHeaders ? { ...BASE_HEADERS, ...extraHeaders } : BASE_HEADERS,
      });
    const rpcErr = (code, message) => jsonResp(200, { jsonrpc: "2.0", id: rpcId, error: { code, message } });

    const liveSlot = this.browserShares.get(pairing.userId);
    const effReadOnly = liveSlot ? liveSlot.readOnly : pairing.readOnly;
    const strRule = (maxLength, extra = {}) => ({ type: "string", minLength: 1, maxLength, ...extra });
    const makeTool = (action, description, properties, required, ro) => ({
      name: `agentme_browser_${action}`,
      description,
      inputSchema: { type: "object", properties, required, additionalProperties: false },
      annotations: { readOnlyHint: ro, destructiveHint: false, idempotentHint: ro, openWorldHint: true },
    });
    const tools = effReadOnly
      ? [
          makeTool("read", "Read the active AgentMe browser tab text and links.", {}, [], true),
          makeTool("navigate", "Open an HTTP/HTTPS URL in the shared tab.", { url: strRule(2048) }, ["url"], true),
          makeTool("search", "Search the web in AgentMe built-in browser.", { query: strRule(500), engine: { type: "string", enum: ["bing", "google", "baidu", "duckduckgo"] } }, ["query"], true),
          makeTool("scroll", "Scroll vertically one viewport.", { direction: { type: "string", enum: ["up", "down"] } }, ["direction"], true),
          makeTool("back", "Go back in history.", {}, [], true),
          makeTool("list_tabs", "List shared tabs.", {}, [], true),
          makeTool("open_tab", "Open a new shared tab.", { url: strRule(2048) }, ["url"], true),
          makeTool("switch_tab", "Switch to a shared tab.", { tab: strRule(24) }, ["tab"], true),
        ]
      : [
          makeTool("read", "Read the currently shared AgentMe tab.", {}, [], true),
          makeTool("navigate", "Open a URL.", { observation: strRule(36), url: strRule(2048) }, ["observation", "url"], false),
          makeTool("back", "Go back.", { observation: strRule(36) }, ["observation"], false),
          makeTool("click", "Click an element.", { observation: strRule(36), element: strRule(5) }, ["observation", "element"], false),
          makeTool("type", "Type text.", { observation: strRule(36), element: strRule(5), text: strRule(2000) }, ["observation", "element", "text"], false),
          makeTool("select", "Select an option.", { observation: strRule(36), element: strRule(5), option: strRule(160) }, ["observation", "element", "option"], false),
          makeTool("search", "Submit search.", { observation: strRule(36), element: strRule(5) }, ["observation", "element"], false),
          makeTool("scroll", "Scroll viewport.", { observation: strRule(36), direction: { type: "string", enum: ["up", "down"] } }, ["observation", "direction"], false),
          makeTool("list_tabs", "List shared tabs.", {}, [], true),
          makeTool("open_tab", "Open a new tab.", { url: strRule(2048) }, ["url"], false),
          makeTool("switch_tab", "Switch tab.", { tab: strRule(24) }, ["tab"], false),
        ];

    if (rpcMethod === "initialize") {
      if (pairing.memberAccount && pathCaller && pathCaller !== pairing.memberAccount) {
        return jsonError(403, "caller_mismatch", "路径调用方与当前配对成员身份不匹配");
      }
      // Mcp-Session-Id is routing-only and never encodes caller identity.
      const sid = `sess_${crypto.randomUUID().replace(/-/g, "")}`;
      return reply(
        {
          protocolVersion: protocols.includes(params.protocolVersion) ? params.protocolVersion : protocols[0],
          capabilities: { tools: {} },
          serverInfo: { name: "agentme-sync-browser", version: "1.0.0" },
          instructions: "Use these tools to read and search the user's AgentMe built-in browser. Each connected Muse account receives its own dedicated browser tab and runs concurrently in parallel.",
        },
        { "Mcp-Session-Id": sid }
      );
    }
    if (rpcMethod === "ping") return reply({});
    if (rpcMethod === "tools/list") return reply({ tools });
    if (rpcMethod === "tools/call") {
      if (pairing.memberAccount && pathCaller && pathCaller !== pairing.memberAccount) {
        return jsonError(403, "caller_mismatch", "路径调用方与当前配对成员身份不匹配");
      }
      const tool = tools.find((t) => t.name === params.name);
      const args = params.arguments ?? {};
      const argsValid =
        tool &&
        args &&
        typeof args === "object" &&
        !Array.isArray(args) &&
        tool.inputSchema.required.every((k) => Object.prototype.hasOwnProperty.call(args, k)) &&
        Object.keys(args).every((k) => Object.prototype.hasOwnProperty.call(tool.inputSchema.properties, k)) &&
        Object.entries(args).every(([k, v]) => {
          const r = tool.inputSchema.properties[k];
          return (
            typeof v === "string" &&
            (!r.minLength || v.length >= r.minLength) &&
            (!r.maxLength || v.length <= r.maxLength) &&
            (!r.enum || r.enum.includes(v)) &&
            (k !== "observation" || /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(v))
          );
        });
      if (!argsValid) return rpcErr(-32602, "Unknown tool or invalid arguments.");
      if (!liveSlot) {
        return reply({
          content: [{ type: "text", text: "AgentMe desktop is not connected or browser sharing is turned off." }],
          isError: true,
        });
      }
      const action = tool.name.slice("agentme_browser_".length);
      const callerId = pairing.memberAccount
        ? pairing.memberAccount
        : pathCaller || liveSlot.hostAccount;
      const job = {
        id: crypto.randomUUID(),
        action,
        args,
        account: callerId,
      };
      const envTimeout = Number(this.env?.MCP_CALL_TIMEOUT_MS);
      const callTimeoutMs = Number.isFinite(envTimeout) && envTimeout >= 20 ? envTimeout : 20_000;
      const call = {
        job,
        rpcKey: job.id,
        createdAtMs: Date.now(),
        resolve: null,
      };
      liveSlot.queue.push(call);
      this.persistBrowserJob(liveSlot, call, "queued");
      const outcomePromise = this.waitForBrowserJob(liveSlot, call, callTimeoutMs);
      this.wakeBrowserShareSlot(liveSlot);
      const outcome = await outcomePromise;
      return reply({ content: [{ type: "text", text: outcome.text }], isError: outcome.isError });
    }
    return rpcErr(-32601, "Method not found");
  }
}

export default {
  async fetch(request, env) {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: BASE_HEADERS });
    }
    const id = env.SYNC_HUB.idFromName("primary");
    const stub = env.SYNC_HUB.get(id);
    return stub.fetch(request);
  },
};
