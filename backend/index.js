/**
 * Proof service for Hakediş.
 *
 * Reclaim's zkFetch cannot generate proofs in the browser, so this stateless service generates
 * them. It keeps no data; anyone can run their own instance.
 *
 * Configuration (.env):
 *   APPLICATION_IDS, APPLICATION_SECRETS  comma separated Reclaim application ids and secrets;
 *                                         requests are distributed among them round-robin
 *   ALLOWED_ORIGINS                       comma separated CORS origins (default http://localhost:3000)
 *   RATE_LIMIT_PER_MINUTE                 proof requests per IP per minute (default 20)
 *   PORT                                  default 8080
 */

const path = require("path");
const dotenv = require("dotenv");
const { ReclaimClient } = require("@reclaimprotocol/zk-fetch");
const Reclaim = require("@reclaimprotocol/js-sdk");

const { createApp } = require("./app");

dotenv.config({ path: path.join(__dirname, ".env") });

const list = (value) => (value ?? "").split(",").map((item) => item.trim()).filter(Boolean);

const applicationIds = list(process.env.APPLICATION_IDS);
const applicationSecrets = list(process.env.APPLICATION_SECRETS);
if (applicationIds.length === 0 || applicationIds.length !== applicationSecrets.length) {
  throw new Error("APPLICATION_IDS and APPLICATION_SECRETS must be set and have the same length");
}

const clients = applicationIds.map((id, i) => new ReclaimClient(id, applicationSecrets[i]));
let next = 0;

const app = createApp({
  zkFetch: (url, publicOptions, privateOptions) => {
    const client = clients[next];
    next = (next + 1) % clients.length;
    return client.zkFetch(url, publicOptions, privateOptions);
  },
  // zkFetch proofs have no Reclaim provider config, so only the attestor signatures are verified
  // here; the response content is checked by the contract.
  verifyProof: async (proof) =>
    (await Reclaim.verifyProof(proof, { dangerouslyDisableContentValidation: true })).isVerified,
  transformForOnchain: Reclaim.transformForOnchain,
  allowedOrigins: list(process.env.ALLOWED_ORIGINS ?? "http://localhost:3000"),
  rateLimit: { windowMs: 60_000, max: Number(process.env.RATE_LIMIT_PER_MINUTE ?? 20) },
});

const port = Number(process.env.PORT ?? 8080);
app.listen(port, () => console.log(`Proof service listening on port ${port}`));
