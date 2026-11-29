import { NextResponse } from "next/server";
import { ApiError } from "@/lib/api/http";
import { platformApiInternalOrigin } from "@/lib/platformApi";

/**
 * Runs one `platform-api` call from a BFF route handler and turns the
 * outcome into this app's own response: the backend's JSON and status on
 * success, `{ detail }` with the backend's status on an API error, 502
 * when it can't be reached at all. Same error shape as `api/auth/login`.
 */
export async function platformRoute<T>(
  call: (origin: string) => Promise<T>,
  successStatus = 200,
): Promise<NextResponse> {
  try {
    const data = await call(platformApiInternalOrigin());
    return NextResponse.json(data ?? { ok: true }, { status: successStatus });
  } catch (error) {
    if (error instanceof ApiError) {
      return NextResponse.json(
        { detail: error.problem?.detail ?? error.message },
        { status: error.status },
      );
    }
    return NextResponse.json({ detail: "The platform backend is unreachable." }, { status: 502 });
  }
}

/** The request's JSON body, or `null` when it isn't valid JSON. */
export async function jsonBody(request: Request): Promise<Record<string, unknown> | null> {
  const body = await request.json().catch(() => null);
  return body && typeof body === "object" && !Array.isArray(body) ? body : null;
}
