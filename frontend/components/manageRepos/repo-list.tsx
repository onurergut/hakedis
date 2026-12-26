import React from "react";
import { motion } from "framer-motion";
import Link from "next/link";
import { FaGithub } from "react-icons/fa";
import { ArrowRight } from "lucide-react";

interface AdminRepo {
  id: number;
  name: string;
  fullName: string;
  url: string;
  description: string;
  createdAt: string;
}

interface RepoListProps {
  repos: AdminRepo[];
  onRepoClick: (repoId: number) => void;
}

export const RepoList: React.FC<RepoListProps> = ({ repos, onRepoClick }) => {
  return (
    <div className="grid gap-4">
      {repos.map((repo) => (
        <motion.div
          key={repo.id}
          onClick={() => onRepoClick(repo.id)}
          initial={{ opacity: 0, y: 20 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -20 }}
          whileTap={{ scale: 0.98 }}
          className="group relative rounded-xl bg-white border border-zinc-300 cursor-pointer hover:border-emerald-600"
        >
          <div className="relative z-10 p-6">
            <div className="flex items-center justify-between gap-6">
              <div className="flex-1 space-y-4">
                <div className="flex flex-wrap items-center gap-4">
                  <Link
                    href={repo.url}
                    target="_blank"
                    className="px-4 py-2 text-sm bg-white text-zinc-700 rounded-lg border border-zinc-300 flex items-center gap-2 hover:border-emerald-600 hover:text-emerald-800 transition-colors"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <FaGithub className="text-zinc-600 group-hover:text-emerald-800 transition-colors" />
                    {repo.fullName}
                  </Link>
                  <div className="flex items-center gap-2 text-sm text-zinc-600 group-hover:text-emerald-800 transition-colors">
                    <span className="w-1.5 h-1.5 rounded-full bg-current" />
                    {new Date(repo.createdAt).toLocaleDateString()}
                  </div>
                </div>
                <p className="text-zinc-600 group-hover:text-zinc-800 transition-colors line-clamp-2 leading-relaxed">
                  {repo.description || "No description provided"}
                </p>
              </div>
              <div className="hidden md:flex items-center gap-2 text-emerald-700 group-hover:text-emerald-800 transition-colors">
                <span className="text-sm">Click to configure</span>
                <ArrowRight />
              </div>
            </div>
          </div>
          <div className="absolute inset-0 rounded-xl bg-gradient-to-br from-green-400/5 to-transparent opacity-0 group-hover:opacity-50 transition-opacity" />
        </motion.div>
      ))}
    </div>
  );
};
