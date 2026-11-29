import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createTemplate,
  deleteTemplate,
  issueCertificate,
  listStudentCertificates,
  listTemplates,
  myCertificatePdf,
  myCertificates,
  studentCertificatePdf,
  updateTemplate,
} from "./certificates";

describe("certificates api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists certificate templates", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listTemplates("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/certificate-templates");
    expect(init.method).toBe("GET");
  });

  it("creates a template with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createTemplate("http://api.test", "token-123", {
      title: "Certificate of Completion",
      body: "Awarded to {name}",
      kind: "certificate",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/certificate-templates");
    expect(init.method).toBe("POST");
  });

  it("updates a template with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await updateTemplate("http://api.test", "token-123", "template-1", {
      title: "Updated",
      body: "Updated body",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/certificate-templates/template-1");
    expect(init.method).toBe("PUT");
  });

  it("deletes a template with a DELETE", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteTemplate("http://api.test", "token-123", "template-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/certificate-templates/template-1");
    expect(init.method).toBe("DELETE");
  });

  it("issues a certificate with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await issueCertificate("http://api.test", "token-123", "student-1", {
      template_id: "template-1",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/student-1/certificates");
    expect(init.method).toBe("POST");
  });

  it("lists a student's certificates", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listStudentCertificates("http://api.test", "token-123", "student-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/student-1/certificates");
  });

  it("reads the caller's own certificates", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myCertificates("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/certificates");
  });

  it("downloads a student's certificate PDF", async () => {
    const blob = new Blob(["%PDF"], { type: "application/pdf" });
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(blob, { status: 200, headers: { "Content-Type": "application/pdf" } }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const result = await studentCertificatePdf("http://api.test", "token-123", "student-1", "cert-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/students/student-1/certificates/cert-1/pdf");
    expect(result.type).toBe("application/pdf");
  });

  it("downloads the caller's own certificate PDF", async () => {
    const blob = new Blob(["%PDF"], { type: "application/pdf" });
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(blob, { status: 200, headers: { "Content-Type": "application/pdf" } }),
    );
    vi.stubGlobal("fetch", fetchMock);

    await myCertificatePdf("http://api.test", "token-123", "cert-1");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/certificates/cert-1/pdf");
  });
});
