---
sidebar_position: 5
title: Testing
---

# Testing

```bash
cd web
npm test              # vitest run, all files
npx vitest library    # only files matching "library"
npx vitest --watch
```

Vitest runs in jsdom with Testing Library and `@testing-library/jest-dom`
matchers (`vitest.setup.ts`). The `@/` path alias works in tests just as it
does in the app (`vitest.config.ts`).

## What gets a test

| Code | Test | Example |
|---|---|---|
| Every API module (`lib/api/*.ts`) | One test per function: the URL, the method, the query string and the body | `lib/api/library.test.ts` |
| UI primitives (`components/ui/*`) | Rendering and variants | `StatusChip.test.tsx`, `DataTable.test.tsx` |
| Contexts and helpers in `lib/` | Behaviour, including edge cases | `AuthContext.test.tsx`, `tenant.test.ts`, `format.test.ts` |
| Personas | Roles map to the right console, and routes map to their persona | `personas.test.ts` |

Page components are not unit-tested. They are thin wiring over tested API
modules and primitives. Check them by running the app against a real backend
(see the root README) in both light and dark mode.

## Testing an API module

Stub `fetch`, call the function, then assert on what was sent:

```ts
import { afterEach, describe, expect, it, vi } from "vitest";
import { listItems, createItem } from "./library";

describe("library api", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("lists items, optionally filtered by q", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listItems("http://api.test", "token-123", "tolkien");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items?q=tolkien");
  });

  it("creates an item with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createItem("http://api.test", "token-123", { title: "The Hobbit", kind: "book" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items");
    expect(init.method).toBe("POST");
  });
});
```

For error handling, return a non-2xx `Response` with a problem-details body
and assert that the promise rejects with an `ApiError` carrying that status
(see `http.test.ts`).

## Before you open a PR

All four must pass:

```bash
npm run lint && npm run typecheck && npm test && npm run build
```

`typecheck` can report errors from stale `.next/types` after you delete a
page. Run `npm run build` once, or delete `.next/`, then check again.

## Backend tests

The backend has its own suite (`cargo test --workspace`; see
[Adding an endpoint](/backend/adding-an-endpoint)). When a feature changes
both sides, both suites must pass.
