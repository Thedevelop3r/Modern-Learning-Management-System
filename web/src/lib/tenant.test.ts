import { afterEach, describe, expect, it, vi } from "vitest";
import { apiOriginForTenant, apiOriginForTenantInternal, tenantForwardedHeaders } from "./tenant";

describe("tenant origins", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("uses one API host per organisation in the browser when a template is set", () => {
    vi.stubEnv("NEXT_PUBLIC_API_HOST_TEMPLATE", "{tenant}.modernlms.localhost:8080");
    expect(apiOriginForTenant("hps")).toBe("http://hps.modernlms.localhost:8080");
  });

  it("prefers the internal host on the server, even with a template", () => {
    vi.stubEnv("NEXT_PUBLIC_API_HOST_TEMPLATE", "{tenant}.modernlms.localhost:8080");
    vi.stubEnv("TENANT_API_INTERNAL_HOST", "lms-api:8080");
    expect(apiOriginForTenantInternal("hps")).toBe("http://lms-api:8080");
  });

  it("falls back to the template, then the dev host, on the server", () => {
    vi.stubEnv("TENANT_API_INTERNAL_HOST", "");
    vi.stubEnv("NEXT_PUBLIC_API_HOST_TEMPLATE", "{tenant}.api.example.com");
    expect(apiOriginForTenantInternal("hps")).toBe("http://hps.api.example.com");
    vi.stubEnv("NEXT_PUBLIC_API_HOST_TEMPLATE", "");
    vi.stubEnv("NEXT_PUBLIC_DEV_TENANT_HOST", "dev.modernlms.localhost:8080");
    expect(apiOriginForTenantInternal("hps")).toBe("http://dev.modernlms.localhost:8080");
  });

  it("names the organisation in X-Forwarded-Host", () => {
    expect(tenantForwardedHeaders("hps")).toEqual({ "X-Forwarded-Host": "hps.modernlms.localhost" });
    vi.stubEnv("PLATFORM_DOMAIN", "modernlms.app");
    expect(tenantForwardedHeaders("hps")).toEqual({ "X-Forwarded-Host": "hps.modernlms.app" });
    expect(tenantForwardedHeaders(null)).toEqual({});
  });
});
