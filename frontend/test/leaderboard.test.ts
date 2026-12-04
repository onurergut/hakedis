import { test } from "node:test";
import assert from "node:assert/strict";

import { aggregateLeaderboard, type RewardTx } from "../utils/leaderboard.ts";

const HAKEDIS = "wasm1hakedis";

const attrs = (pairs: [string, string][]) => pairs.map(([key, value]) => ({ key, value }));

function rewardTx(opts: {
  contract?: string;
  user: string;
  org?: string;
  repo?: string;
  pr: string;
  rewards: object[];
}): RewardTx {
  return {
    events: [
      {
        type: "wasm-pr_reward",
        attributes: attrs([
          ["_contract_address", opts.contract ?? HAKEDIS],
          ["org", opts.org ?? "org"],
          ["repo", opts.repo ?? "repo"],
          ["pr", opts.pr],
          ["user", opts.user],
        ]),
      },
      ...opts.rewards.map((reward) => ({
        type: "wasm-reward",
        attributes: attrs([["reward", JSON.stringify(reward)]]),
      })),
    ],
  };
}

const token = (amount: string) => ({ token: { denom: "wasm1token", amount } });
const nft = { nft: { collection_name: "c", symbol: "S", id: 1 } };

test("sums token rewards and counts PRs per GitHub user", () => {
  const board = aggregateLeaderboard(
    [
      rewardTx({ user: "1", pr: "10", rewards: [token("100")] }),
      rewardTx({ user: "1", pr: "11", rewards: [token("50"), token("25")] }),
      rewardTx({ user: "2", pr: "12", rewards: [token("30")] }),
    ],
    HAKEDIS,
  );
  assert.deepEqual(board, [
    { rank: 1, githubUserId: "1", points: 175, prs: 2, badges: 0 },
    { rank: 2, githubUserId: "2", points: 30, prs: 1, badges: 0 },
  ]);
});

test("counts NFT rewards as badges", () => {
  const board = aggregateLeaderboard([rewardTx({ user: "7", pr: "1", rewards: [nft, token("5")] })], HAKEDIS);
  assert.equal(board[0].badges, 1);
  assert.equal(board[0].points, 5);
});

test("ignores events emitted by other contracts", () => {
  const board = aggregateLeaderboard(
    [rewardTx({ contract: "wasm1other", user: "9", pr: "1", rewards: [token("1000")] })],
    HAKEDIS,
  );
  assert.deepEqual(board, []);
});

test("counts the same PR only once even if indexed twice", () => {
  const tx = rewardTx({ user: "3", pr: "5", rewards: [token("10")] });
  const board = aggregateLeaderboard([tx, tx], HAKEDIS);
  assert.equal(board[0].prs, 1);
  assert.equal(board[0].points, 10);
});

test("breaks point ties by the number of PRs", () => {
  const board = aggregateLeaderboard(
    [
      rewardTx({ user: "a", pr: "1", rewards: [token("10")] }),
      rewardTx({ user: "b", pr: "2", rewards: [token("5")] }),
      rewardTx({ user: "b", pr: "3", rewards: [token("5")] }),
    ],
    HAKEDIS,
  );
  assert.deepEqual(
    board.map((e) => [e.githubUserId, e.rank]),
    [
      ["b", 1],
      ["a", 2],
    ],
  );
});

test("skips malformed reward attributes", () => {
  const tx = rewardTx({ user: "4", pr: "1", rewards: [token("10")] });
  tx.events.push({ type: "wasm-reward", attributes: attrs([["reward", "not json"]]) });
  const board = aggregateLeaderboard([tx], HAKEDIS);
  assert.equal(board[0].points, 10);
});
