import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Enrollments",
};

export default function StudentEnrollmentsLayout({ children }: { children: React.ReactNode }) {
  return children;
}
