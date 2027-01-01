import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Platform Sign In",
};

export default function PlatformLoginLayout({ children }: { children: React.ReactNode }) {
  return children;
}
