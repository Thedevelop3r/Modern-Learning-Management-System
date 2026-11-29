"use client";

import { loader } from "@monaco-editor/react";
// The bare API, not the package root: `monaco-editor`'s index pulls in every
// language plus the CSS/HTML/JSON/TypeScript services (~6 MB). The webpack
// plugin adds the editor features and only the languages it lists.
import * as monaco from "monaco-editor/editor/editor.api";

/**
 * Points `@monaco-editor/react` at the `monaco-editor` package bundled
 * into this app (via `next.config.ts`'s `MonacoWebpackPlugin`) instead
 * of its own default: fetching Monaco's core from a public CDN
 * (jsdelivr) at runtime. Importing this module (for its side effect —
 * nothing here is called directly) before any `<Editor>` renders is
 * `@monaco-editor/react`'s own documented way to self-host.
 */
loader.config({ monaco });
