import { NextRequest, NextResponse } from "next/server";
import { ApiError } from "@/lib/api/http";
import {
  DEFAULT_TENANT_SLUG,
  TENANT_COOKIE,
  apiOriginForTenantInternal,
  tenantForwardedHeaders,
} from "@/lib/tenant";

/** Where a BFF route reaches the request's organisation's `lms-api`, and how it names it. */
export function tenantTarget(request: NextRequest): { origin: string; headers: Record<string, string> } {
  const slug = request.cookies.get(TENANT_COOKIE)?.value ?? DEFAULT_TENANT_SLUG;
  return { origin: apiOriginForTenantInternal(slug), headers: tenantForwardedHeaders(slug) };
}

/**
 * Runs one `lms-api` call for the request's organisation and turns the
 * outcome into this app's own response, the same shape as
 * `platformRoute`: the backend's JSON and status, `{ detail }` on an API
 * error, 502 when it can't be reached.
 */
export async function tenantRoute<T>(
  request: NextRequest,
  call: (origin: string, headers: Record<string, string>) => Promise<T>,
  successStatus = 200,
): Promise<NextResponse> {
  const { origin, headers } = tenantTarget(request);
  try {
    const data = await call(origin, headers);
    return NextResponse.json(data ?? { ok: true }, { status: successStatus });
  } catch (error) {
    return errorResponse(error);
  }
}

export function errorResponse(error: unknown): NextResponse {
  if (error instanceof ApiError) {
    return NextResponse.json({ detail: error.problem?.detail ?? error.message }, { status: error.status });
  }
  return NextResponse.json({ detail: "The backend is unreachable." }, { status: 502 });
}
