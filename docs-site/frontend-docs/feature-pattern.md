---
sidebar_position: 4
title: The feature module pattern
---

# The feature module pattern

Every feature has the same few pieces. Using the library as the example:

```
web/src/lib/api/types.ts                 LibraryItem, Loan, ItemBody, ...  (wire types)
web/src/lib/api/library.ts               listItems, createItem, issueItem, ...
web/src/lib/api/library.test.ts          one test per function
web/src/app/organization/library/page.tsx   the admin screen
web/src/app/students/library/page.tsx       the student's own view
web/src/lib/personas.ts                  a "Library" NavItem per persona
```

## 1. Wire types: `lib/api/types.ts`

Copy them from the backend's response structs, field for field and in
`snake_case`. Don't rename or reshape them here; if a screen wants a
friendlier shape, derive it in the screen.

```ts
export type LibraryItemKind = "book" | "journal" | "media" | "other";

export type LibraryItem = {
  id: string;
  title: string;
  kind: LibraryItemKind;
  available_copies: number;
  // ...
};
```

Request bodies get their own types (`ItemBody`, `ItemUpdateBody`), with
optional fields marked `?`.

## 2. The API module: `lib/api/<resource>.ts`

Write one function per endpoint. Each takes `origin` and `accessToken`
first, then path parameters, then the body. Each returns the typed promise
from `apiRequest`. No React, no state, and no error handling: `apiRequest`
throws an `ApiError`, and the screen decides what to show.

```ts
export function issueItem(
  origin: string,
  accessToken: string,
  itemId: string,
  body: IssueBody,
): Promise<Loan> {
  return apiRequest<Loan>(origin, `/v1/library/items/${itemId}/issue`, {
    method: "POST",
    accessToken,
    body,
  });
}
```

- Put query parameters in `searchParams`. `undefined` values are dropped.
- For an endpoint that returns a file (a PDF), use `apiBlobRequest`, then
  `lib/download.ts` to save it.
- Calls that go to platform-api take that origin from `lib/platformApi.ts`
  instead of `clientApiOrigin()`.

## 3. The screen: `app/<persona>/<feature>/page.tsx`

- Add `"use client"` at the top: screens use hooks.
- Build from the UI primitives: `GlassCard` for panels, `DataTable` for
  lists (it handles loading, error and empty states), `StatTile` for numbers, and `StatusChip` for statuses.
- Put a dialog in its own small component in the same file (as
  `IssueDialog` is). Move it to `src/components/<feature>/` once two screens
  need it.
- Read with `useQuery`, write with `useMutation`, report with `useToast`
  (see [Data and state](./state-management)).
- Hide or disable actions the user can't take, but treat the backend's 403
  as the real check. The UI is never the security boundary.

## 4. Navigation: `lib/personas.ts`

Add one entry to the persona's `nav` list:

```ts
{ label: "Library", href: "/organization/library", icon: LocalLibraryOutlinedIcon },
```

`personas.test.ts` covers role-to-persona mapping and route lookup. It does
not check that each `href` has a page, so open every new link yourself.
