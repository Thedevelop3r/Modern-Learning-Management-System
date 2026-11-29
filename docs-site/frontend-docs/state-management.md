---
sidebar_position: 3
title: Data and state
---

# Data and state

There are three kinds of state, and each has one home.

| Kind | Where | Examples |
|---|---|---|
| **Server state** | TanStack Query | lists, records, dashboards |
| **Session state** | React context | the access token, the signed-in user, toasts |
| **UI state** | `useState` in the component | dialog open, form fields, filters |

There is no global store. If you are about to add one, the data probably
belongs in a query.

## Server state with TanStack Query

`src/lib/QueryProvider.tsx` creates one `QueryClient` for the app, with a
30-second `staleTime` and no refetch on window focus.

### Reading

```tsx
const { accessToken } = useAuth();

const itemsQuery = useQuery({
  queryKey: ["library-items", accessToken, search],
  queryFn: () => listItems(clientApiOrigin(), accessToken as string, search),
  enabled: !!accessToken,
});
```

- **Always** gate on `enabled: !!accessToken`. Before sign-in the token is
  `null`, and the call would 401.
- Start the key with a short resource name (`"library-items"`), then
  everything the result depends on.
- Show `isPending` with a skeleton or disabled control, and `isError` with a
  message. Never leave a blank screen.
- For live-ish data (chat, the fake inbox), set `refetchInterval` on that one
  query rather than polling by hand.

### Writing

```tsx
const queryClient = useQueryClient();
const { showToast } = useToast();

const issueMutation = useMutation({
  mutationFn: () => issueItem(clientApiOrigin(), accessToken as string, item.id, body),
  onSuccess: () => {
    showToast(`${item.title} issued.`, "success");
    queryClient.invalidateQueries({ queryKey: ["library-items"] });
    queryClient.invalidateQueries({ queryKey: ["library-loans"] });
  },
  onError: (error) => {
    showToast(error instanceof ApiError ? error.message : "Could not issue this item.", "error");
  },
});
```

- After a write, invalidate every key prefix it changes. Don't patch the
  cache by hand unless the screen really needs instant feedback.
- Surface the backend's own message. `ApiError.message` is the RFC 7807
  `detail` (or `title`) from the backend.
- Disable the submit button while `isPending`.

## Session state

### `useAuth()` (tenant users)

```ts
const { status, accessToken, me, login, logout, restore } = useAuth();
```

| Field | Meaning |
|---|---|
| `status` | `"anonymous"`, `"authenticating"` or `"authenticated"` |
| `accessToken` | in memory only; gone after a full page reload |
| `me` | the signed-in user (`GET /v1/me`) |
| `login(login, password)` | resolves to `signed-in`, `two-factor` (with a challenge) or `error` |
| `restore()` | signs back in from the refresh cookie after a reload. Concurrent calls share one request. |

### `usePlatformAuth()` (platform staff)

The same shape, for `/provisioner`, backed by platform-api and its own
cookie.

### `useToast()`

```ts
showToast("Saved.", "success"); // or "error", "info", "warning"
```

Use toasts for the result of an action. Use inline text for field
validation, and an alert inside the page for a failed load.
