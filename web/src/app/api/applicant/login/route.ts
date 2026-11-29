import { NextRequest, NextResponse } from "next/server";
import { applicantLogin } from "@/lib/api/portal";
import { ApiError } from "@/lib/api/http";
import { jsonBody } from "@/lib/platformRoute";
import { errorResponse, tenantTarget } from "@/lib/tenantRoute";
import { withApplicantSession } from "@/lib/applicantSession";

/** Signs an applicant in (sets the session cookie). */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.email !== "string" || typeof body.password !== "string") {
    return NextResponse.json({ detail: "email and password are required" }, { status: 422 });
  }
  const { origin, headers } = tenantTarget(request);
  try {
    return withApplicantSession(request, await applicantLogin(origin, body.email, body.password, { headers }));
  } catch (error) {
    if (error instanceof ApiError && error.status === 401) {
      return NextResponse.json({ detail: "That email and password don't match an account." }, { status: 401 });
    }
    return errorResponse(error);
  }
}
