import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Grading",
};

export default function GradingLayout({ children }: { children: React.ReactNode }) {
  return children;
}
