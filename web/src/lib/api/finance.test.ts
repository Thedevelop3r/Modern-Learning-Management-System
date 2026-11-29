import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createFeeStructure,
  createInvoice,
  deleteFeeStructure,
  generateInvoices,
  listDefaulters,
  listFeeStructures,
  listInvoices,
  markInvoicePaid,
  myInvoices,
  updateFeeStructure,
  waiveInvoice,
} from "./finance";

describe("finance api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists fee structures", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listFeeStructures("http://api.test", "token-123");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/fee-structures");
    expect(init.method).toBe("GET");
  });

  it("creates a fee structure with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createFeeStructure("http://api.test", "token-123", {
      term_id: "term-1",
      category: "Tuition",
      amount: 500,
      due_on: "2026-01-15",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/fee-structures");
    expect(init.method).toBe("POST");
  });

  it("updates a fee structure with a PUT", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await updateFeeStructure("http://api.test", "token-123", "structure-1", {
      term_id: "term-1",
      category: "Tuition",
      amount: 600,
      due_on: "2026-01-20",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/fee-structures/structure-1");
    expect(init.method).toBe("PUT");
  });

  it("deletes a fee structure with a DELETE", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteFeeStructure("http://api.test", "token-123", "structure-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/fee-structures/structure-1");
    expect(init.method).toBe("DELETE");
  });

  it("generates invoices with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await generateInvoices("http://api.test", "token-123", "structure-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/fee-structures/structure-1/generate-invoices");
    expect(init.method).toBe("POST");
  });

  it("lists invoices with filters", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listInvoices("http://api.test", "token-123", { status: "pending" });

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/invoices?status=pending");
  });

  it("creates an invoice with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createInvoice("http://api.test", "token-123", {
      student_user_id: "student-1",
      term_id: "term-1",
      description: "Lab fee",
      amount: 50,
      due_on: "2026-02-01",
    });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/invoices");
    expect(init.method).toBe("POST");
  });

  it("marks an invoice paid with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await markInvoicePaid("http://api.test", "token-123", "invoice-1", { note: "Cash" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/invoices/invoice-1/mark-paid");
    expect(init.method).toBe("POST");
  });

  it("waives an invoice with a POST", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await waiveInvoice("http://api.test", "token-123", "invoice-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/invoices/invoice-1/waive");
    expect(init.method).toBe("POST");
  });

  it("lists defaulters", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listDefaulters("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/finance/defaulters");
  });

  it("reads the caller's own invoices", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myInvoices("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/invoices");
  });
});
