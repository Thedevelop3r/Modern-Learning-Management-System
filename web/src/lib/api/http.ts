import type { ProblemDetails } from "./types";

export class ApiError extends Error {
  readonly status: number;
  readonly problem: ProblemDetails | undefined;

  constructor(status: number, problem?: ProblemDetails | string, message?: string) {
    const resolvedProblem = typeof problem === "string" ? undefined : problem;
    const resolvedMessage =
      message ??
      (typeof problem === "string"
        ? problem
        : resolvedProblem?.detail ?? resolvedProblem?.title ?? `Request failed with status ${status}`);
    super(resolvedMessage);
    this.name = "ApiError";
    this.status = status;
    this.problem = resolvedProblem;
  }
}

export type ApiRequestInit = {
  method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  body?: unknown;
  accessToken?: string | null;
  searchParams?: Record<string, string | undefined>;
  /** Extra request headers, e.g. `tenantForwardedHeaders` from a BFF route. */
  headers?: Record<string, string>;
};

/**
 * Low-level JSON fetch against a backend origin resolved by the caller
 * (see `lib/tenant.ts`). Used both from Next.js Route Handlers (the BFF
 * — has the refresh cookie, talks to the real backend server-side) and,
 * for already-authenticated reads where the backend allows the
 * frontend's origin, directly from client components.
 */
export async function apiRequestWithHeaders<T>(
  origin: string,
  path: string,
  init: ApiRequestInit = {},
): Promise<{ data: T; headers: Headers }> {
  const url = new URL(path, origin);
  if (init.searchParams) {
    for (const [key, value] of Object.entries(init.searchParams)) {
      if (value !== undefined) url.searchParams.set(key, value);
    }
  }

  const headers: Record<string, string> = { Accept: "application/json", ...init.headers };
  if (init.body !== undefined) headers["Content-Type"] = "application/json";
  if (init.accessToken) headers.Authorization = `Bearer ${init.accessToken}`;

  const response = await fetch(url, {
    method: init.method ?? "GET",
    headers,
    body: init.body !== undefined ? JSON.stringify(init.body) : undefined,
    cache: "no-store",
  });

  if (response.status === 204) return { data: undefined as T, headers: response.headers };

  const text = await response.text();
  const data = text ? JSON.parse(text) : undefined;

  if (!response.ok) {
    const problem = data as ProblemDetails | undefined;
    throw new ApiError(
      response.status,
      problem,
      problem?.detail ?? problem?.title ?? `Request failed with status ${response.status}`,
    );
  }

  return { data: data as T, headers: response.headers };
}

export async function apiRequest<T>(
  origin: string,
  path: string,
  init: ApiRequestInit = {},
): Promise<T> {
  const { data } = await apiRequestWithHeaders<T>(origin, path, init);
  return data;
}

/**
 * Direct full-URL JSON request helper used by newer feature API modules.
 */
export async function requestJson<T>(url: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  if (!headers.has("Accept")) headers.set("Accept", "application/json");
  if (init.body !== undefined && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  const response = await fetch(url, {
    ...init,
    headers,
    cache: "no-store",
  });
  if (response.status === 204) return undefined as T;
  const text = await response.text();
  const data = text ? JSON.parse(text) : undefined;
  if (!response.ok) {
    const problem = data as ProblemDetails | undefined;
    throw new ApiError(
      response.status,
      problem,
      problem?.detail ?? problem?.title ?? `Request failed with status ${response.status}`,
    );
  }
  return data as T;
}

/**
 * For the few endpoints that return a file directly (a PDF, so far) with
 * no JSON envelope — `apiRequest` always parses the body as JSON, so
 * those bypass it for a raw fetch + `Blob` instead.
 */
export async function apiBlobRequest(
  origin: string,
  path: string,
  accessToken: string,
  searchParams?: Record<string, string | undefined>,
): Promise<Blob> {
  const url = new URL(path, origin);
  if (searchParams) {
    for (const [key, value] of Object.entries(searchParams)) {
      if (value !== undefined) {
        url.searchParams.set(key, value);
      }
    }
  }
  const response = await fetch(url, {
    headers: { Authorization: `Bearer ${accessToken}` },
    cache: "no-store",
  });
  if (!response.ok) {
    throw new ApiError(response.status, undefined, `Request failed with status ${response.status}`);
  }
  return response.blob();
}
