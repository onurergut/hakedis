"use client";
import { motion } from "framer-motion";
import Image from "next/image";
import { Session } from "next-auth";
import ShareProfileButton from "@/components/profile/share-profile";

export function ProfileTab({ session }: { session: Session | null }) {
  return (
    <motion.div
      key="profile"
      initial="hidden"
      animate="visible"
      exit="exit"
      transition={{ duration: 0.2 }}
      className="space-y-8"
    >
      <div className="bg-zinc-100 rounded-xl border border-zinc-300 p-6">
        <h2 className="text-xl font-bold mb-6">Profile</h2>
        {session?.user ? (
          <div className="flex items-center gap-4">
            <Image
              src={session.user.image || "/placeholder-user.jpg"}
              alt={`Avatar of ${session.user.name || "User"}`}
              width={60}
              height={60}
              className="rounded-full"
            />
            <div>
              <p className="text-lg font-medium">{session.user.name || "No Name"}</p>
              <p className="text-zinc-600 text-sm">{session.user.email}</p>
              {session.user.githubUsername && (
                <p className="text-zinc-600 text-sm mt-1">GitHub: {session.user.githubUsername}</p>
              )}
            </div>
          </div>
        ) : (
          <p className="text-zinc-600">You need to sign in to see your profile.</p>
        )}
      </div>
      <div className="bg-zinc-100 rounded-xl border border-zinc-300 p-6">
        <ShareProfileButton />
      </div>
    </motion.div>
  );
}
