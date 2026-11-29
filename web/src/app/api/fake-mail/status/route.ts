import { fakeMailStatus } from "@/lib/api/fakeMail";
import { platformRoute } from "@/lib/platformRoute";

/** Whether fake email is available, so signup pages know whether to offer it. */
export async function GET() {
  return platformRoute((origin) => fakeMailStatus(origin));
}
