import { NextRequest, NextResponse } from "next/server";
import { slugAvailability } from "@/lib/api/signup";
import { platformRoute } from "@/lib/platformRoute";

/** Whether an organisation address is free, checked as `/signup` is filled in. */
export async function GET(request: NextRequest) {
  const slug = request.nextUrl.searchParams.get("slug");
  if (!slug) {
    return NextResponse.json({ detail: "slug is required" }, { status: 422 });
  }
  return platformRoute((origin) => slugAvailability(origin, slug));
}
