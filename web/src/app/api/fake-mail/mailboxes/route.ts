import { NextRequest, NextResponse } from "next/server";
import { createFakeMailbox } from "@/lib/api/fakeMail";
import { jsonBody, platformRoute } from "@/lib/platformRoute";

/** Creates a fake inbox; the response carries its generated password, once. */
export async function POST(request: NextRequest) {
  const body = await jsonBody(request);
  if (!body || typeof body.display_name !== "string") {
    return NextResponse.json({ detail: "display_name is required" }, { status: 422 });
  }
  const displayName = body.display_name;
  return platformRoute((origin) => createFakeMailbox(origin, displayName), 201);
}
