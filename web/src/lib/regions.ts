/**
 * Choices for the signup form's country and time zone fields. The backend
 * accepts any ISO 3166-1 alpha-2 code and any IANA zone name; these lists
 * only make the common ones easy to pick.
 */

const COUNTRY_CODES = [
  "PK", "AE", "SA", "QA", "KW", "BH", "OM", "EG", "JO", "TR", "IN", "BD", "LK", "NP", "AF",
  "IR", "IQ", "MY", "ID", "SG", "PH", "CN", "JP", "KR", "AU", "NZ", "GB", "IE", "DE", "FR",
  "NL", "ES", "IT", "SE", "NO", "DK", "FI", "PL", "US", "CA", "MX", "BR", "AR", "ZA", "NG",
  "KE", "GH", "MA", "TZ", "UG",
];

export type Country = { code: string; name: string };

export function countryOptions(locale = "en"): Country[] {
  let names: Intl.DisplayNames | null = null;
  try {
    names = new Intl.DisplayNames([locale], { type: "region" });
  } catch {
    names = null;
  }
  return COUNTRY_CODES.map((code) => ({ code, name: names?.of(code) ?? code })).sort((a, b) =>
    a.name.localeCompare(b.name),
  );
}

const FALLBACK_TIME_ZONES = [
  "Asia/Karachi", "Asia/Dubai", "Asia/Riyadh", "Asia/Kolkata", "Asia/Dhaka", "Asia/Kuala_Lumpur",
  "Asia/Singapore", "Asia/Tokyo", "Africa/Cairo", "Africa/Lagos", "Africa/Nairobi",
  "Europe/London", "Europe/Berlin", "Europe/Istanbul", "America/New_York", "America/Chicago",
  "America/Los_Angeles", "Australia/Sydney", "UTC",
];

export function timeZoneOptions(): string[] {
  const supported = (Intl as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf;
  try {
    const zones = supported?.("timeZone");
    if (zones && zones.length > 0) return zones;
  } catch {
    // Older runtimes: fall through to the short list.
  }
  return FALLBACK_TIME_ZONES;
}

export function browserTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}
