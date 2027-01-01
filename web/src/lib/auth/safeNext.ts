/**
 * Validates a post-login `?next=` redirect target so only relative
 * same-origin paths are accepted (blocks `//evil.example`, `https://...`,
 * and backslash tricks like `/\evil.example`).
 */
export function safeNextPath(next: string | null | undefined, fallback: string): string {
  if (!next) return fallback;
  if (!next.startsWith("/") || next.startsWith("//") || next.startsWith("/\\")) {
    return fallback;
  }
  return next;
}
