import { describe, expect, it } from "vitest";
import { secureCookieFor } from "./cookies";

function request(url: string, headers: Record<string, string> = {}) {
  return { headers: new Headers(headers), nextUrl: new URL(url) };
}

describe("secureCookieFor", () => {
  it("is false over plain http, whatever the host", () => {
    expect(secureCookieFor(request("http://localhost:3000/api/auth/login"))).toBe(false);
    expect(secureCookieFor(request("http://192.168.1.20:3000/api/auth/login"))).toBe(false);
  });

  it("is true over https", () => {
    expect(secureCookieFor(request("https://lms.example.com/api/auth/login"))).toBe(true);
  });

  it("trusts the first X-Forwarded-Proto hop from a TLS-terminating proxy", () => {
    expect(secureCookieFor(request("http://web:3000/api/auth/login", { "x-forwarded-proto": "https" }))).toBe(true);
    expect(secureCookieFor(request("http://web:3000/api/auth/login", { "x-forwarded-proto": "https, http" }))).toBe(true);
    expect(secureCookieFor(request("https://web/api/auth/login", { "x-forwarded-proto": "http" }))).toBe(false);
  });
});
