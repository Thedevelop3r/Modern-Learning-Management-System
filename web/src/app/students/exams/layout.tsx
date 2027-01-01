import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Exams",
};

export default function StudentExamsLayout({ children }: { children: React.ReactNode }) {
  return children;
}
