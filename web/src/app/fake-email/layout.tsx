import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Test Inbox",
};

export default function FakeEmailLayout({ children }: { children: React.ReactNode }) {
  return children;
}
