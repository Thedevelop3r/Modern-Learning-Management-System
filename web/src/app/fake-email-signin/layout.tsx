import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Test Inbox Sign In",
};

export default function FakeEmailSigninLayout({ children }: { children: React.ReactNode }) {
  return children;
}
