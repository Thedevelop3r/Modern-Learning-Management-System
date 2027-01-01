import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Grades",
};

export default function StudentGradesLayout({ children }: { children: React.ReactNode }) {
  return children;
}
