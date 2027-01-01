"use client";

import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import en from "./messages/en.json";
import ar from "./messages/ar.json";
import ur from "./messages/ur.json";

export const SUPPORTED_UI_LOCALES = ["en", "ar", "ur"] as const;
export type UiLocale = (typeof SUPPORTED_UI_LOCALES)[number];

export type MessageKey = keyof typeof en;

export const UI_LOCALE_LABELS: Record<UiLocale, string> = {
  en: "English",
  ar: "العربية",
  ur: "اردو",
};

const CATALOGS: Record<UiLocale, Record<string, string>> = { en, ar, ur };
const RTL_LOCALES: ReadonlySet<UiLocale> = new Set(["ar", "ur"]);
const STORAGE_KEY = "mlms-ui-locale";

export function isUiLocale(value: string): value is UiLocale {
  return (SUPPORTED_UI_LOCALES as readonly string[]).includes(value);
}

export function isRtlLocale(locale: UiLocale): boolean {
  return RTL_LOCALES.has(locale);
}

export function translate(
  locale: UiLocale,
  key: MessageKey,
  params?: Record<string, string | number>,
): string {
  const template = CATALOGS[locale]?.[key] ?? en[key] ?? key;
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (_, name: string) =>
    name in params ? String(params[name]) : `{${name}}`,
  );
}

type I18nContextValue = {
  locale: UiLocale;
  dir: "ltr" | "rtl";
  setLocale: (next: UiLocale) => void;
  t: (key: MessageKey, params?: Record<string, string | number>) => string;
};

const I18nContext = createContext<I18nContextValue>({
  locale: "en",
  dir: "ltr",
  setLocale: () => {},
  t: (key, params) => translate("en", key, params),
});

export function I18nProvider({ children }: { children: React.ReactNode }) {
  const [locale, setLocaleState] = useState<UiLocale>("en");

  useEffect(() => {
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      if (saved && isUiLocale(saved)) {
        // One-time mount sync from persisted locale preference.
        // eslint-disable-next-line react-hooks/set-state-in-effect
        setLocaleState(saved);
      }
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }, []);

  const setLocale = useCallback((next: UiLocale) => {
    setLocaleState(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Best-effort persistence.
    }
  }, []);

  const dir: "ltr" | "rtl" = isRtlLocale(locale) ? "rtl" : "ltr";

  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.dir = dir;
      document.documentElement.lang = locale;
    }
  }, [dir, locale]);

  const value = useMemo<I18nContextValue>(
    () => ({
      locale,
      dir,
      setLocale,
      t: (key, params) => translate(locale, key, params),
    }),
    [locale, dir, setLocale],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
