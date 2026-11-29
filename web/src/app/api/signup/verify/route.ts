import { NextRequest, NextResponse } from "next/server";
import { verifySignup } from "@/lib/api/signup";
import { jsonBody, platformRoute } from "@/lib/platformRoute";

/** Confirms a signup from its emailed link (`/verify-email?token=…`). */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.token !== "string" || !body.token) {
    return NextResponse.json({ detail: "token is required" }, { status: 422 });
  }
  const token = body.token;
  return platformRoute((origin) => verifySignup(origin, token));
}
