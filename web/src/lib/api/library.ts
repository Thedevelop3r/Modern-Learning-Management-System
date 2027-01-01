import { apiRequest, apiRequestWithHeaders } from "./http";
import type { IssueBody, ItemBody, ItemUpdateBody, LibraryItem, Loan } from "./types";

export type LibraryItemsPage = { items: LibraryItem[]; total: number };
export type LibraryLoansPage = { items: Loan[]; total: number };

export function listItems(
  origin: string,
  accessToken: string,
  q?: string,
): Promise<LibraryItem[]> {
  return apiRequest<LibraryItem[]>(origin, "/v1/library/items", {
    accessToken,
    searchParams: { q },
  });
}

export async function listItemsPage(
  origin: string,
  accessToken: string,
  params: { q?: string; limit?: number; offset?: number } = {},
): Promise<LibraryItemsPage> {
  const { data, headers } = await apiRequestWithHeaders<LibraryItem[]>(origin, "/v1/library/items", {
    accessToken,
    searchParams: {
      q: params.q || undefined,
      limit: params.limit !== undefined ? String(params.limit) : undefined,
      offset: params.offset !== undefined ? String(params.offset) : undefined,
    },
  });
  const totalHeader = headers.get("x-total-count");
  const total = totalHeader ? Number(totalHeader) : data.length;
  return { items: data, total: Number.isFinite(total) ? total : data.length };
}

export function createItem(
  origin: string,
  accessToken: string,
  body: ItemBody,
): Promise<LibraryItem> {
  return apiRequest<LibraryItem>(origin, "/v1/library/items", {
    method: "POST",
    accessToken,
    body,
  });
}

export function updateItem(
  origin: string,
  accessToken: string,
  id: string,
  body: ItemUpdateBody,
): Promise<LibraryItem> {
  return apiRequest<LibraryItem>(origin, `/v1/library/items/${id}`, {
    method: "PATCH",
    accessToken,
    body,
  });
}

export function deleteItem(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/library/items/${id}`, { method: "DELETE", accessToken });
}

export function issueItem(
  origin: string,
  accessToken: string,
  itemId: string,
  body: IssueBody,
): Promise<Loan> {
  return apiRequest<Loan>(origin, `/v1/library/items/${itemId}/issue`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function returnLoan(origin: string, accessToken: string, id: string): Promise<Loan> {
  return apiRequest<Loan>(origin, `/v1/library/loans/${id}/return`, {
    method: "POST",
    accessToken,
  });
}

export function listLoans(
  origin: string,
  accessToken: string,
  status?: "open" | "returned",
): Promise<Loan[]> {
  return apiRequest<Loan[]>(origin, "/v1/library/loans", {
    accessToken,
    searchParams: { status },
  });
}

export async function listLoansPage(
  origin: string,
  accessToken: string,
  params: { status?: "open" | "returned"; limit?: number; offset?: number } = {},
): Promise<LibraryLoansPage> {
  const { data, headers } = await apiRequestWithHeaders<Loan[]>(origin, "/v1/library/loans", {
    accessToken,
    searchParams: {
      status: params.status || undefined,
      limit: params.limit !== undefined ? String(params.limit) : undefined,
      offset: params.offset !== undefined ? String(params.offset) : undefined,
    },
  });
  const totalHeader = headers.get("x-total-count");
  const total = totalHeader ? Number(totalHeader) : data.length;
  return { items: data, total: Number.isFinite(total) ? total : data.length };
}

export function myLoans(origin: string, accessToken: string): Promise<Loan[]> {
  return apiRequest<Loan[]>(origin, "/v1/me/library/loans", { accessToken });
}
