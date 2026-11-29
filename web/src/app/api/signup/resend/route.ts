import { NextRequest, NextResponse } from "next/server";
import { resendSignupLink } from "@/lib/api/signup";
import { jsonBody, platformRoute } from "@/lib/platformRoute";

/**
 * Asks for a new verification link. Always 202 when the backend accepts
 * the request, whether or not a link was actually sent (the backend
 * doesn't reveal which signups exist).
 */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.slug !== "string" || typeof body.email !== "string") {
    return NextResponse.json({ detail: "slug and email are required" }, { status: 422 });
  }
  const { slug, email } = body as { slug: string; email: string };
  return platformRoute((origin) => resendSignupLink(origin, slug, email), 202);
}
