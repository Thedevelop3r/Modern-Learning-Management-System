import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Initial Setup | Modern LMS",
};

export default function SetupLayout({ children }: { children: React.ReactNode }) {
  return children;
}
