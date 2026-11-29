import { organizationStatus } from "@/lib/api/signup";
import { platformRoute } from "@/lib/platformRoute";

/** Signup and provisioning progress, polled by `/verify-email`. */
export async function GET(_request: Request, { params }: { params: Promise<{ slug: string }> }) {
  const { slug } = await params;
  return platformRoute((origin) => organizationStatus(origin, slug));
}
