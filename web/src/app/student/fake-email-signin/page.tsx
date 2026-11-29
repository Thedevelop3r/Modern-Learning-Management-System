import { redirect } from "next/navigation";

/** The address named in the original request; the fake inbox lives at one place for everyone. */
export default async function StudentFakeEmailSignIn({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(await searchParams)) {
    if (typeof value === "string") params.set(key, value);
  }
  const query = params.toString();
  redirect(query ? `/fake-email-signin?${query}` : "/fake-email-signin");
}
