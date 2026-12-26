"use client";
import { useEffect, useState } from "react";
import { motion } from "framer-motion";
import { FaCodeBranch, FaCoins, FaTrophy } from "react-icons/fa";
import { useSession } from "next-auth/react";

import { fetchLeaderboard, type LeaderboardRow } from "@/utils/leaderboard-data";

export function LeaderboardTab() {
  const { data: session } = useSession();
  const currentUser = session?.user?.githubUsername;
  const [entries, setEntries] = useState<LeaderboardRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    fetchLeaderboard(session?.accessToken)
      .then((rows) => !cancelled && setEntries(rows))
      .catch((e) => !cancelled && setError(e instanceof Error ? e.message : String(e)))
      .finally(() => !cancelled && setLoading(false));
    return () => {
      cancelled = true;
    };
  }, [session?.accessToken]);

  const shortenName = (name: string) => {
    if (name.length <= 6) return name;
    return `${name.slice(0, 3)}***${name.slice(-2)}`;
  };

  return (
    <motion.div
      initial={{ opacity: 0, y: 20 }}
      animate={{ opacity: 1, y: 0 }}
      className="relative rounded-xl bg-white shadow-lg border border-zinc-300"
    >
      <div className="absolute top-0 left-8 right-8 h-px bg-gradient-to-r from-zinc-500/0 via-zinc-500/50 to-zinc-500/0" />

      <div className="relative z-10 p-6">
        <div className="flex flex-col space-y-4">
          <div className="flex items-center justify-between mb-4">
            <h2 className="text-lg font-semibold text-zinc-700">
              Leaderboard
            </h2>
            <div className="flex gap-2">
              <span className="text-sm px-3 py-1.5 rounded-lg bg-zinc-200 text-zinc-700 ring-1 ring-zinc-300">
                All time
              </span>
            </div>
          </div>

          <div className="space-y-3">
            {loading && <p className="text-sm text-zinc-600">Loading rewards from the chain…</p>}
            {error && <p className="text-sm text-red-700">Could not load the leaderboard: {error}</p>}
            {!loading && !error && entries.length === 0 && (
              <p className="text-sm text-zinc-600">No pull request has been rewarded yet.</p>
            )}
            {entries.map((entry) => {
              const name = entry.login ?? `#${entry.githubUserId}`;
              const isCurrentUser = entry.login !== null && entry.login === currentUser;
              return (
                <motion.div
                  key={entry.githubUserId}
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  className={`group flex items-center justify-between p-4 rounded-lg transition-all ${
                    isCurrentUser
                      ? "bg-emerald-500/10 border border-emerald-600/40"
                      : "hover:bg-zinc-100"
                  }`}
                >
                  <div className="flex items-center gap-4 w-1/2">
                    <span
                      className={`text-sm font-medium ${
                        entry.rank === 1 ? "text-amber-700" : "text-zinc-600"
                      }`}
                    >
                      #{entry.rank}
                    </span>
                    <div className="flex items-center gap-3">
                      <div
                        className={`w-8 h-8 rounded-full flex items-center justify-center text-sm ${
                          isCurrentUser
                            ? "bg-emerald-600 text-white"
                            : "bg-zinc-200 text-zinc-700"
                        }`}
                      >
                        {name.replace("#", "")[0]?.toUpperCase()}
                      </div>
                      <span
                        className={`font-medium ${
                          isCurrentUser ? "text-emerald-700" : "text-zinc-700"
                        }`}
                      >
                        {isCurrentUser ? name : shortenName(name)}
                      </span>
                    </div>
                  </div>

                  <div className="flex items-center gap-6 w-1/2">
                    <div className="flex items-center gap-2 text-zinc-700 justify-end" title="Rewarded pull requests">
                      <FaCodeBranch className="text-emerald-700" />
                      <span className="font-medium">{entry.prs}</span>
                    </div>
                    <div className="flex items-center gap-2 text-zinc-700 w-1/2 justify-end" title="Token rewards">
                      <FaCoins className="text-amber-700" />
                      <span className="font-medium">{entry.points}</span>
                    </div>

                    <div className="flex items-center gap-2 w-1/2 justify-end">
                      {[...Array(entry.badges)].map((_, i) => (
                        <div
                          key={i}
                          className="p-1.5 rounded-md bg-purple-100 flex items-center justify-center ring-1 ring-purple-500/50"
                        >
                          <FaTrophy className="text-sm text-purple-700" />
                        </div>
                      ))}
                    </div>
                  </div>
                </motion.div>
              );
            })}
          </div>
        </div>
      </div>
    </motion.div>
  );
}
