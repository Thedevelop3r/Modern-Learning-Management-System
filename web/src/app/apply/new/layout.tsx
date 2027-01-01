import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "New Application",
};

export default function ApplyNewLayout({ children }: { children: React.ReactNode }) {
  return children;
}
