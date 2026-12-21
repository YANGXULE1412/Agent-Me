import test from "node:test";
import assert from "node:assert/strict";
import worker, { RelayDropDO, RelayRateLimitDO } from "../src/index.js";

function createStorage() {
  const values = new Map();
  return {
    async get(key) {
      return values.get(key);
    },
    async put(key, value) {
      if (typeof key === "object" && key !== null) {
        for (const [entryKey, entryValue] of Object.entries(key)) values.set(entryKey, entryValue);
      } else {
        values.set(key, value);
      }
    },
    async delete(key) {
      values.delete(key);
    },
    async deleteAll() {
      values.clear();
    },
    async setAlarm() {},
    async deleteAlarm() {},
    values,
  };
}

function createState() {
  return { storage: createStorage() };
}

function validDrop(id = "a".repeat(24)) {
  return {
    id,
    nonce: "nonce",
    ciphertext: "encrypted-payload",
    tokenHash: "b".repeat(64),
    deleteTokenHash: "c".repeat(64),
    ttlSecs: 60,
    maxDownloads: 1,
  };
}

test("RelayRateLimitDO returns 429 after the configured bucket is full", async () => {
  const state = createState();
  const limiter = new RelayRateLimitDO(state);
  const headers = {
    "x-rate-limit-max": "2",
    "x-rate-limit-window-ms": "60000",
  };
  assert.equal((await limiter.fetch(new Request("https://relay.internal/rate", { method: "POST", headers }))).status, 204);
  assert.equal((await limiter.fetch(new Request("https://relay.internal/rate", { method: "POST", headers }))).status, 204);
  const limited = await limiter.fetch(new Request("https://relay.internal/rate", { method: "POST", headers }));
  assert.equal(limited.status, 429);
  assert.equal(limited.headers.get("Retry-After"), "60");
  assert.equal(limited.headers.get("X-RateLimit-Remaining"), "0");
});

test("/v1/drop fails closed when the rate limiter binding is missing", async () => {
  const response = await worker.fetch(
    new Request("https://relay.example/v1/drop", {
      method: "POST",
      body: JSON.stringify(validDrop()),
      headers: { "content-type": "application/json" },
    }),
    { RELAY_DROPS: { idFromName() {}, get() {} } }
  );
  assert.equal(response.status, 503);
  assert.equal((await response.json()).error, "rate_limiter_unavailable");
});

test("/v1/drop checks the per-address limiter before creating a drop", async () => {
  const state = createState();
  const drop = new RelayDropDO(state, {});
  let limiterCalls = 0;
  const env = {
    RELAY_LIMITER: {
      idFromName(name) {
        assert.match(name, /^[a-f0-9]{64}$/);
        return name;
      },
      get() {
        return {
          async fetch() {
            limiterCalls += 1;
            return new Response(null, { status: 204 });
          },
        };
      },
    },
    RELAY_DROPS: {
      idFromName(name) {
        return name;
      },
      get() {
        return {
          fetch(input, init) {
            return drop.fetch(input instanceof Request ? input : new Request(input, init));
          },
        };
      },
    },
  };
  const response = await worker.fetch(
    new Request("https://relay.example/v1/drop", {
      method: "POST",
      body: JSON.stringify(validDrop()),
      headers: {
        "content-type": "application/json",
        "CF-Connecting-IP": "203.0.113.4",
      },
    }),
    env
  );
  assert.equal(response.status, 201);
  assert.equal(limiterCalls, 1);
});
