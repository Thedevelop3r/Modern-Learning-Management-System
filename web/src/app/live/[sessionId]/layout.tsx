import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Live Class",
};

export default function LiveSessionLayout({ children }: { children: React.ReactNode }) {
  return children;
}
