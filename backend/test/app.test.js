const { test } = require("node:test");
const assert = require("node:assert/strict");

const { createApp } = require("../app");

const PROOF = { claimData: {}, signatures: ["0x01"] };
const ONCHAIN = { claimInfo: { provider: "http" }, signedClaim: { signatures: ["0x01"] } };

function makeApp(overrides = {}) {
  const calls = [];
  const app = createApp({
    zkFetch: async (url, publicOptions, privateOptions) => {
      calls.push({ url, publicOptions, privateOptions });
      return PROOF;
    },
    verifyProof: async () => true,
    transformForOnchain: () => ONCHAIN,
    allowedOrigins: ["http://localhost:3000"],
    rateLimit: { windowMs: 60_000, max: 100 },
    ...overrides,
  });
  return { app, calls };
}

async function withServer(app, fn) {
  const server = app.listen(0);
  await new Promise((resolve) => server.once("listening", resolve));
  const base = `http://127.0.0.1:${server.address().port}`;
  try {
    return await fn(base);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
}

function post(base, path, body, headers = {}) {
  return fetch(base + path, {
    method: "POST",
    headers: { "Content-Type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
}

test("proof-pr returns the on-chain proof for a valid request", async () => {
  const { app, calls } = makeApp();
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-pr", { org: "CosmWasm", repo: "cw-plus", pullId: 931 });
    assert.equal(res.status, 201);
    assert.deepEqual(await res.json(), { proofData: ONCHAIN });
    assert.equal(calls[0].url, "https://api.github.com/repos/CosmWasm/cw-plus/pulls/931");
  });
});

test("proof-pr rejects path traversal in the repository name", async () => {
  const { app, calls } = makeApp();
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-pr", { org: "..", repo: "user", pullId: 1 });
    assert.equal(res.status, 400);
    assert.equal(calls.length, 0);
  });
});

test("proof-pr rejects a non-numeric pull request id", async () => {
  const { app, calls } = makeApp();
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-pr", { org: "a", repo: "b", pullId: "1?x=1" });
    assert.equal(res.status, 400);
    assert.equal(calls.length, 0);
  });
});

test("proof-repo-owner rejects an invalid owner name", async () => {
  const { app, calls } = makeApp();
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-repo-owner", {
      repoOwner: "a/b",
      repo: "c",
      accessToken: "gho_x",
    });
    assert.equal(res.status, 400);
    assert.equal(calls.length, 0);
  });
});

test("proof-user keeps the access token in the private options", async () => {
  const { app, calls } = makeApp();
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-user", { accessToken: "gho_secret" });
    assert.equal(res.status, 201);
    assert.equal(calls[0].url, "https://api.github.com/user");
    assert.ok(!JSON.stringify(calls[0].publicOptions).includes("gho_secret"));
    assert.equal(calls[0].privateOptions.headers.Authorization, "Bearer gho_secret");
  });
});

test("a proof that fails verification is not returned", async () => {
  const { app } = makeApp({ verifyProof: async () => false });
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-pr", { org: "a", repo: "b", pullId: 1 });
    assert.equal(res.status, 502);
    assert.ok(!("proofData" in (await res.json())));
  });
});

test("internal errors are not leaked to the client", async () => {
  const { app } = makeApp({
    zkFetch: async () => {
      throw new Error("secret internal detail");
    },
  });
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-pr", { org: "a", repo: "b", pullId: 1 });
    assert.equal(res.status, 500);
    assert.ok(!(await res.text()).includes("secret internal detail"));
  });
});

test("GitHub 404 is reported as not found", async () => {
  const { app } = makeApp({
    zkFetch: async () => {
      throw new Error('Provider returned error 404"');
    },
  });
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-pr", { org: "a", repo: "b", pullId: 1 });
    assert.equal(res.status, 404);
  });
});

test("CORS allows only configured origins", async () => {
  const { app } = makeApp();
  await withServer(app, async (base) => {
    const ok = await fetch(base + "/index", { headers: { Origin: "http://localhost:3000" } });
    assert.equal(ok.headers.get("access-control-allow-origin"), "http://localhost:3000");
    const bad = await fetch(base + "/index", { headers: { Origin: "https://evil.example" } });
    assert.equal(bad.headers.get("access-control-allow-origin"), null);
  });
});

test("requests over the rate limit are rejected", async () => {
  const { app } = makeApp({ rateLimit: { windowMs: 60_000, max: 2 } });
  await withServer(app, async (base) => {
    const body = { org: "a", repo: "b", pullId: 1 };
    assert.equal((await post(base, "/proof-pr", body)).status, 201);
    assert.equal((await post(base, "/proof-pr", body)).status, 201);
    assert.equal((await post(base, "/proof-pr", body)).status, 429);
  });
});

test("oversized request bodies are rejected", async () => {
  const { app } = makeApp();
  await withServer(app, async (base) => {
    const res = await post(base, "/proof-user", { accessToken: "x".repeat(20_000) });
    assert.equal(res.status, 413);
  });
});
