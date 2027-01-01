import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Mail",
};

export default function StudentMailLayout({ children }: { children: React.ReactNode }) {
  return children;
}
