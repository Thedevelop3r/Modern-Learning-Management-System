import { NextRequest } from "next/server";
import { fetchPublicPortal } from "@/lib/api/portal";
import { tenantRoute } from "@/lib/tenantRoute";

/** The organisation's public admission portal. */
export async function GET(request: NextRequest) {
  return tenantRoute(request, (origin, headers) => fetchPublicPortal(origin, { headers }));
}
