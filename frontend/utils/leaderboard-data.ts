import { Comet38Client } from "@cosmjs/tendermint-rpc";

import { contract_address, rpc_url } from "@/utils/consts";
import { aggregateLeaderboard, type LeaderboardEntry, type RewardTx } from "@/utils/leaderboard";

export type LeaderboardRow = LeaderboardEntry & { login: string | null };

const PER_PAGE = 100;
const MAX_PAGES = 20;

/** Fetches every transaction in which the Hakediş contract rewarded a PR. */
async function fetchRewardTxs(): Promise<RewardTx[]> {
  const client = await Comet38Client.connect(rpc_url);
  try {
    const txs: RewardTx[] = [];
    for (let page = 1; page <= MAX_PAGES; page++) {
      const response = await client.txSearch({
        query: `wasm-pr_reward._contract_address='${contract_address}'`,
        page,
        per_page: PER_PAGE,
        order_by: "asc",
      });
      for (const tx of response.txs) {
        txs.push({
          events: tx.result.events.map((event) => ({
            type: event.type,
            attributes: event.attributes.map(({ key, value }) => ({ key, value })),
          })),
        });
      }
      if (txs.length >= response.totalCount || response.txs.length === 0) break;
    }
    return txs;
  } finally {
    client.disconnect();
  }
}

const loginCache = new Map<string, string | null>();

/** Resolves a numeric GitHub user id to its login; null if it cannot be resolved. */
async function githubLogin(id: string, accessToken?: string): Promise<string | null> {
  if (loginCache.has(id)) return loginCache.get(id) ?? null;
  try {
    const res = await fetch(`https://api.github.com/user/${encodeURIComponent(id)}`, {
      headers: accessToken ? { Authorization: `Bearer ${accessToken}` } : undefined,
    });
    const login = res.ok ? ((await res.json()).login as string) : null;
    loginCache.set(id, login);
    return login;
  } catch {
    return null;
  }
}

export async function fetchLeaderboard(accessToken?: string): Promise<LeaderboardRow[]> {
  const board = aggregateLeaderboard(await fetchRewardTxs(), contract_address);
  return Promise.all(
    board.map(async (entry) => ({ ...entry, login: await githubLogin(entry.githubUserId, accessToken) })),
  );
}
