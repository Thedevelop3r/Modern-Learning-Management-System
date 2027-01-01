import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Students",
};

export default function OrganizationStudentsLayout({ children }: { children: React.ReactNode }) {
  return children;
}
