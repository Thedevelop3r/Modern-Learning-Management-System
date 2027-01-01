import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Library",
};

export default function StudentLibraryLayout({ children }: { children: React.ReactNode }) {
  return children;
}
