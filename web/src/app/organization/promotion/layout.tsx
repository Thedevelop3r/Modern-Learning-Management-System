import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Promotion",
};

export default function PromotionLayout({ children }: { children: React.ReactNode }) {
  return children;
}
