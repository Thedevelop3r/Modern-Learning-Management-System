import { NextRequest, NextResponse } from "next/server";
import { signUpOrganization, type SignupRequest } from "@/lib/api/signup";
import { jsonBody, platformRoute } from "@/lib/platformRoute";

/** Organisation signup (`/signup`), proxied to `platform-api`'s `POST /v1/signup`. */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.organization !== "object" || typeof body.admin !== "object") {
    return NextResponse.json({ detail: "organization and admin are required" }, { status: 422 });
  }
  return platformRoute((origin) => signUpOrganization(origin, body as SignupRequest), 202);
}
