import { NextRequest, NextResponse } from "next/server";
import { applicantVerify } from "@/lib/api/portal";
import { jsonBody } from "@/lib/platformRoute";
import { errorResponse, tenantTarget } from "@/lib/tenantRoute";
import { withApplicantSession } from "@/lib/applicantSession";

/** Confirms the email with its code and signs in (sets the session cookie). */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.email !== "string" || typeof body.code !== "string") {
    return NextResponse.json({ detail: "email and code are required" }, { status: 422 });
  }
  const { origin, headers } = tenantTarget(request);
  try {
    return withApplicantSession(request, await applicantVerify(origin, body.email, body.code, { headers }));
  } catch (error) {
    return errorResponse(error);
  }
}
