---
title: Internationalization (i18n)
---

# Internationalization in the Web App

The web UI uses a typed, zero-dependency message catalog in `web/src/lib/i18n/`.

## Supported locales

- `en` — English (LTR, default)
- `ar` — Arabic (RTL)
- `ur` — Urdu (RTL)

## Using translations in a component

```tsx
"use client";

import { useI18n } from "@/lib/i18n";

export function ExampleHeader() {
  const { t } = useI18n();
  return <h1>{t("students.calendar.title")}</h1>;
}
```

## Adding a new language

1. Copy `web/src/lib/i18n/messages/en.json` to `web/src/lib/i18n/messages/<code >.json` and translate every value.
2. Add the locale code to `SUPPORTED_UI_LOCALES`, `UI_LOCALE_LABELS`, and `CATALOGS` in `web/src/lib/i18n/index.tsx`.
3. If the language is right-to-left, add its code to `RTL_LOCALES` in `web/src/lib/i18n/index.tsx`.
4. Add a unit test case in `web/src/lib/i18n/i18n.test.ts`.
