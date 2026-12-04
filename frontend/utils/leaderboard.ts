/**
 * Builds the leaderboard from the events the Hakediş contract emits when a PR is rewarded.
 *
 * Every rewarded PR produces one `wasm-pr_reward` event (from the Hakediş contract) and one
 * `wasm-reward` event per reward (from the reward contracts) in the same transaction.
 */

export type EventAttribute = { key: string; value: string };
export type TxEvent = { type: string; attributes: EventAttribute[] };
export type RewardTx = { events: TxEvent[] };

export type LeaderboardEntry = {
  rank: number;
  githubUserId: string;
  /** Sum of token reward amounts, in the tokens' smallest unit. */
  points: number;
  /** Number of rewarded pull requests. */
  prs: number;
  /** Number of NFT rewards. */
  badges: number;
};

const attr = (event: TxEvent, key: string) => event.attributes.find((a) => a.key === key)?.value;

export function aggregateLeaderboard(txs: RewardTx[], hakedisAddress: string): LeaderboardEntry[] {
  const totals = new Map<string, Omit<LeaderboardEntry, "rank">>();
  const seenPrs = new Set<string>();

  for (const tx of txs) {
    const prEvent = tx.events.find(
      (e) => e.type === "wasm-pr_reward" && attr(e, "_contract_address") === hakedisAddress,
    );
    if (!prEvent) continue;

    // The first "user" attribute is the GitHub user id.
    const githubUserId = attr(prEvent, "user");
    if (!githubUserId) continue;

    const prKey = `${attr(prEvent, "org")}/${attr(prEvent, "repo")}#${attr(prEvent, "pr")}`;
    if (seenPrs.has(prKey)) continue;
    seenPrs.add(prKey);

    const entry = totals.get(githubUserId) ?? { githubUserId, points: 0, prs: 0, badges: 0 };
    entry.prs += 1;

    for (const event of tx.events) {
      if (event.type !== "wasm-reward") continue;
      try {
        const reward = JSON.parse(attr(event, "reward") ?? "");
        if (reward?.token) entry.points += Number(reward.token.amount) || 0;
        if (reward?.nft) entry.badges += 1;
      } catch {
        // Not a Hakediş reward attribute; ignore it.
      }
    }

    totals.set(githubUserId, entry);
  }

  return [...totals.values()]
    .sort((a, b) => b.points - a.points || b.prs - a.prs)
    .map((entry, i) => ({ rank: i + 1, ...entry }));
}
