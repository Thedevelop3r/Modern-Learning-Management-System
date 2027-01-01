import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Platform Settings",
};

export default function PlatformSettingsLayout({ children }: { children: React.ReactNode }) {
  return children;
}
