---
sidebar_position: 6
title: Adding a feature
---

# Adding a feature

The recipe for a new screen backed by a new or existing endpoint. Check
each step off as you go.

### 1. Make sure the endpoint exists

Find it in the backend (`backend/bins/lms-api/src/<module>.rs`) or in the
OpenAPI docs at `http://localhost:8080/docs`. If it's missing, build it first:
see [Adding an endpoint](/backend/adding-an-endpoint). Note:

- the path and method
- the request and response structs
- the permission it needs (`authz.rs`), so you know which personas get the screen

### 2. Add the wire types

Add the response and body types to `web/src/lib/api/types.ts`, copied field
for field from the Rust structs.

### 3. Add the API functions and their tests

Create or extend `web/src/lib/api/<resource>.ts`, with one function per
endpoint, and `<resource>.test.ts` beside it. Run:

```bash
npx vitest <resource>
```

### 4. Build the screen

Create `web/src/app/<persona>/<feature>/page.tsx`:

```tsx
"use client";

import { useQuery } from "@tanstack/react-query";
import Typography from "@mui/material/Typography";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { listWidgets } from "@/lib/api/widgets";
import type { Widget } from "@/lib/api/types";

const columns: DataTableColumn<Widget>[] = [
  { key: "name", header: "Name", render: (w) => w.name },
];

export default function WidgetsPage() {
  const { accessToken } = useAuth();
  const widgets = useQuery({
    queryKey: ["widgets", accessToken],
    queryFn: () => listWidgets(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  return (
    <GlassCard>
      <Typography variant="h6" gutterBottom>Widgets</Typography>
      <DataTable
        columns={columns}
        rows={widgets.data}
        rowKey={(w) => w.id}
        isLoading={widgets.isPending}
        error={widgets.error}
        onRetry={() => widgets.refetch()}
        emptyMessage="No widgets yet."
      />
    </GlassCard>
  );
}
```

`DataTable` draws the loading, error-with-retry and empty states for you;
pass it the query's `isPending`, `error` and `refetch`.

### 5. Add it to the menu

Add a `NavItem` to the right persona in `web/src/lib/personas.ts`. Open the
link in the running app to make sure it reaches your page.

### 6. Check it for real

Run the backend and `npm run dev` (see the root README). Then:

- [ ] It loads, and the empty, loading and error states all look right.
- [ ] Every write shows a toast and refreshes the list.
- [ ] A user without the permission doesn't see the action, and the backend still returns 403.
- [ ] It works in light and dark mode, and at phone width (the bottom navigation).

### 7. Run the checks and document it

```bash
npm run lint && npm run typecheck && npm test && npm run build
```

Then update:

- `PROGRESS.md` at the repository root, if the feature changes what is built
- the matching page in `docs-site/users-docs/` if users will see it
- `CHANGELOG.md`, with one line under **Unreleased**
