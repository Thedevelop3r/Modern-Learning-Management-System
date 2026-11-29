import { NextRequest, NextResponse } from "next/server";
import { applicantSignup, type ApplicantSignupBody } from "@/lib/api/portal";
import { jsonBody } from "@/lib/platformRoute";
import { tenantRoute } from "@/lib/tenantRoute";

/** Creates an applicant account; a verification code is emailed. */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.display_name !== "string") {
    return NextResponse.json({ detail: "display_name is required" }, { status: 422 });
  }
  return tenantRoute(
    request,
    (origin, headers) => applicantSignup(origin, body as ApplicantSignupBody, { headers }),
    201,
  );
}
