const express = require("express");
const cors = require("cors");

// GitHub owner/repo names: letters, digits, '-', '_' and '.', but never '.' or '..' alone.
const GITHUB_NAME = /^(?!\.{1,2}$)[A-Za-z0-9_.-]{1,100}$/;
const PULL_NUMBER = /^[1-9][0-9]{0,9}$/;
const MAX_TOKEN_LENGTH = 512;

const isName = (value) => typeof value === "string" && GITHUB_NAME.test(value);
const isPullNumber = (value) => PULL_NUMBER.test(String(value));
const isToken = (value) =>
  typeof value === "string" && value.length > 0 && value.length <= MAX_TOKEN_LENGTH;

/** Fixed-window, per-IP rate limiter. State is in memory, so it resets on restart. */
function rateLimiter({ windowMs, max }) {
  const hits = new Map();
  return (req, res, next) => {
    const now = Date.now();
    const entry = hits.get(req.ip);
    if (!entry || now - entry.start >= windowMs) {
      hits.set(req.ip, { start: now, count: 1 });
      return next();
    }
    entry.count += 1;
    if (entry.count > max) {
      return res.status(429).json({ message: "too_many_requests" });
    }
    return next();
  };
}

function errorResponse(res, error) {
  const message = String(error?.message ?? "");
  if (message.includes("Provider returned error 401")) {
    return res.status(401).json({ message: "not_authorized", error_description: "bad token credentials" });
  }
  if (message.includes("Provider returned error 403")) {
    return res.status(403).json({ message: "forbidden", error_description: "access to the resource was denied" });
  }
  if (message.includes("Provider returned error 404")) {
    return res.status(404).json({ message: "not_found", error_description: "the resource does not exist" });
  }
  return res.status(500).json({ message: "proof_generation_failed" });
}

/**
 * Creates the proof service. The Reclaim functions are injected so the HTTP layer can be tested
 * without network access.
 *
 * @param {object} deps
 * @param {(url: string, publicOptions: object, privateOptions: object) => Promise<object>} deps.zkFetch
 * @param {(proof: object) => Promise<boolean>} deps.verifyProof
 * @param {(proof: object) => object} deps.transformForOnchain
 * @param {string[]} deps.allowedOrigins Origins allowed by CORS.
 * @param {{windowMs: number, max: number}} deps.rateLimit Limit for the proof endpoints.
 */
function createApp({ zkFetch, verifyProof, transformForOnchain, allowedOrigins, rateLimit }) {
  const app = express();

  app.use(cors({ origin: allowedOrigins }));
  app.use(express.json({ limit: "10kb" }));

  app.get("/index", (req, res) => res.status(200).json({ message: "im running" }));

  const limiter = rateLimiter(rateLimit);

  // Generates a zkTLS proof for `url`, verifies the attestor signatures and returns the proof in
  // the format expected by the on-chain verifier.
  const prove = (buildRequest) => async (req, res) => {
    const request = buildRequest(req.body ?? {});
    if (!request) return res.status(400).json({ message: "bad_request" });
    try {
      const proof = await zkFetch(request.url, request.publicOptions, request.privateOptions);
      if (!proof || !(await verifyProof(proof))) {
        return res.status(502).json({ message: "proof_not_verified" });
      }
      return res.status(201).json({ proofData: transformForOnchain(proof) });
    } catch (error) {
      console.error(`proof request for ${request.url} failed:`, error?.message);
      return errorResponse(res, error);
    }
  };

  // Proves that the caller owns a GitHub account. Authenticated: the access token stays in the
  // private options, so it is never part of the proof.
  app.post(
    "/proof-user",
    limiter,
    prove(({ accessToken }) =>
      isToken(accessToken)
        ? {
            url: "https://api.github.com/user",
            publicOptions: { method: "GET", headers: { Accept: "application/vnd.github+json" } },
            privateOptions: {
              headers: { Authorization: `Bearer ${accessToken}` },
              responseMatches: [{ type: "regex", value: '"id"\\s*:\\s*(?<id>\\d+)' }],
            },
          }
        : null,
    ),
  );

  // Proves the state of a pull request. Unauthenticated: anyone may prove a public PR, the
  // contract only rewards PRs of linked users.
  app.post(
    "/proof-pr",
    limiter,
    prove(({ org, repo, pullId }) =>
      isName(org) && isName(repo) && isPullNumber(pullId)
        ? {
            url: `https://api.github.com/repos/${org}/${repo}/pulls/${pullId}`,
            publicOptions: { method: "GET" },
            privateOptions: { responseMatches: [{ type: "regex", value: "(?<json>\\{.+\\})" }] },
          }
        : null,
    ),
  );

  // Proves the caller's permissions on a repository; used by repo admins to register a repo.
  app.post(
    "/proof-repo-owner",
    limiter,
    prove(({ repoOwner, repo, accessToken }) =>
      isName(repoOwner) && isName(repo) && isToken(accessToken)
        ? {
            url: `https://api.github.com/repos/${repoOwner}/${repo}`,
            publicOptions: { method: "GET", headers: { Accept: "application/vnd.github+json" } },
            privateOptions: {
              headers: { Authorization: `Bearer ${accessToken}` },
              responseMatches: [{ type: "regex", value: "(?<json>\\{.+\\})" }],
            },
          }
        : null,
    ),
  );

  // Body parser errors (oversized or malformed JSON).
  app.use((error, req, res, next) => {
    if (error?.type === "entity.too.large") return res.status(413).json({ message: "payload_too_large" });
    if (error?.type === "entity.parse.failed") return res.status(400).json({ message: "bad_request" });
    return next(error);
  });

  return app;
}

module.exports = { createApp };
