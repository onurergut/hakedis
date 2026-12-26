import type { Metadata } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import "./globals.css";
import { getServerSession } from "next-auth/next";
import { Providers } from "@/providers/session-provider";
import { Toaster } from "react-hot-toast";
import { authOptions } from "@/utils/auth";
import React from "react";

const geistSans = Geist({
  variable: "--font-geist-sans",
  subsets: ["latin"],
});

const geistMono = Geist_Mono({
  variable: "--font-geist-mono",
  subsets: ["latin"],
});

export const metadata: Metadata = {
  title: "Hakediş",
  description:
    "Verifiable rewards for open source contributions. A Yildiz Technical University Computer Engineering intermediate project.",
};

export default async function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  const session = await getServerSession(authOptions);

  return (
    <html lang="en" suppressHydrationWarning>
      <body className={`${geistSans.variable} ${geistMono.variable} antialiased`}>
        <div className="overflow-x-hidden min-h-screen bg-zinc-50">
          <div
            aria-hidden="true"
            className="fixed inset-0 pointer-events-none"
            style={{
              backgroundImage: `linear-gradient(to right, rgba(24, 24, 27, 0.05) 1px, transparent 1px), 
                             linear-gradient(to bottom, rgba(24, 24, 27, 0.05) 1px, transparent 1px)`,
              backgroundSize: `50px 50px`,
            }}
          />

          <Toaster
            position="bottom-right"
            toastOptions={{
              style: {
                background: "#ffffff",
                border: "1px solid #a1a1aa",
                color: "#18181b",
                padding: "16px",
                borderRadius: "12px",
              },
              duration: 4000,
            }}
          />

          <Providers session={session}>
            <React.Suspense fallback={<div>Loading...</div>}></React.Suspense>
            <div className="relative z-10">{children}</div>
          </Providers>
        </div>
      </body>
    </html>
  );
}
