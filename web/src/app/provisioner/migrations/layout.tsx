import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Migrations",
};

export default function MigrationsLayout({ children }: { children: React.ReactNode }) {
  return children;
}
