import type { Metadata } from "next";

export const metadata: Metadata = {
  title: "Admission Portal",
};

export default function AdmissionPortalLayout({ children }: { children: React.ReactNode }) {
  return children;
}
