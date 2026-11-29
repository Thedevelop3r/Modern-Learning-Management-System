import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createItem,
  deleteItem,
  issueItem,
  listItems,
  listLoans,
  myLoans,
  returnLoan,
  updateItem,
} from "./library";

describe("library api", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists items, optionally filtered by q", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listItems("http://api.test", "token-123", "tolkien");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items?q=tolkien");
  });

  it("creates an item with a POST to /v1/library/items", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await createItem("http://api.test", "token-123", { title: "The Hobbit", kind: "book" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items");
    expect(init.method).toBe("POST");
  });

  it("updates an item with a PATCH to /v1/library/items/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await updateItem("http://api.test", "token-123", "item-1", { title: "Updated" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items/item-1");
    expect(init.method).toBe("PATCH");
  });

  it("deletes an item with a DELETE to /v1/library/items/{id}", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteItem("http://api.test", "token-123", "item-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items/item-1");
    expect(init.method).toBe("DELETE");
  });

  it("issues an item with a POST to /v1/library/items/{id}/issue", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await issueItem("http://api.test", "token-123", "item-1", { student_user_id: "student-1" });

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/items/item-1/issue");
    expect(init.method).toBe("POST");
  });

  it("returns a loan with a POST to /v1/library/loans/{id}/return", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await returnLoan("http://api.test", "token-123", "loan-1");

    const [url, init] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/loans/loan-1/return");
    expect(init.method).toBe("POST");
  });

  it("lists loans filtered by status", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await listLoans("http://api.test", "token-123", "open");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/library/loans?status=open");
  });

  it("reads the caller's own loans", async () => {
    const fetchMock = vi.fn().mockResolvedValue(new Response("[]", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    await myLoans("http://api.test", "token-123");

    const [url] = fetchMock.mock.calls[0];
    expect(String(url)).toBe("http://api.test/v1/me/library/loans");
  });
});
