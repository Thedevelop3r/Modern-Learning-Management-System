"use client";

import { useSyncExternalStore } from "react";

const subscribeNever = () => () => {};

/**
 * A value only the browser knows (its time zone, its hostname, a cookie),
 * read without a hydration mismatch: the server render and the first client
 * render both use `serverValue`, then React re-renders with `read()`.
 * `read` must return the same primitive for the same browser state.
 */
export function useClientValue<T extends string | number | boolean | null>(
  read: () => T,
  serverValue: T,
): T {
  return useSyncExternalStore(subscribeNever, read, () => serverValue);
}
