import { NextRequest, NextResponse } from "next/server";
import { apiRequest } from "@/lib/api/http";
import { APPLICANT_PUBLIC_ACTIONS } from "@/lib/api/portal";
import { jsonBody } from "@/lib/platformRoute";
import { tenantRoute } from "@/lib/tenantRoute";

type Context = { params: Promise<{ action: string }> };

/** Signed-out applicant actions: `resend-code`, `forgot-password`, `reset-password`. */
export async function POST(request: NextRequest, { params }: Context) {
  const { action } = await params;
  if (!(APPLICANT_PUBLIC_ACTIONS as readonly string[]).includes(action)) {
    return NextResponse.json({ detail: "Not found" }, { status: 404 });
  }
  const body = await jsonBody(request);
  if (!body) {
    return NextResponse.json({ detail: "A JSON body is required" }, { status: 422 });
  }
  return tenantRoute(
    request,
    (origin, headers) => apiRequest(origin, `/v1/applicant/${action}`, { method: "POST", body, headers }),
    action === "reset-password" ? 200 : 202,
  );
}
