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

export interface LibraryFineSettings {
  daily_fine_cents: number;
  grace_days: number;
  auto_invoice_on_return: boolean;
}

export interface IsbnLookupResult {
  isbn: string;
  title: string;
  author: string | null;
}

export function getLibraryFineSettings(
  origin: string,
  accessToken: string,
): Promise<LibraryFineSettings> {
  return apiRequest<LibraryFineSettings>(origin, "/v1/library/fine-settings", { accessToken });
}

export function updateLibraryFineSettings(
  origin: string,
  accessToken: string,
  body: LibraryFineSettings,
): Promise<LibraryFineSettings> {
  return apiRequest<LibraryFineSettings>(origin, "/v1/library/fine-settings", {
    method: "PUT",
    accessToken,
    body,
  });
}

export function lookupIsbn(
  origin: string,
  accessToken: string,
  isbn: string,
): Promise<IsbnLookupResult> {
  return apiRequest<IsbnLookupResult>(origin, `/v1/library/isbn/${encodeURIComponent(isbn)}`, {
    accessToken,
  });
}

export interface LibraryReservation {
  id: string;
  item_id: string;
  item_title: string;
  status: "active" | "fulfilled" | "cancelled";
  created_at: string;
}

export function myReservations(
  origin: string,
  accessToken: string,
): Promise<LibraryReservation[]> {
  return apiRequest<LibraryReservation[]>(origin, "/v1/me/library/reservations", { accessToken });
}

export function reserveItem(
  origin: string,
  accessToken: string,
  itemId: string,
): Promise<LibraryReservation> {
  return apiRequest<LibraryReservation>(origin, `/v1/library/items/${itemId}/reserve`, {
    method: "POST",
    accessToken,
  });
}

export function cancelReservation(
  origin: string,
  accessToken: string,
  reservationId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/me/library/reservations/${reservationId}`, {
    method: "DELETE",
    accessToken,
  });
}

export function renewMyLoan(origin: string, accessToken: string, loanId: string): Promise<Loan> {
  return apiRequest<Loan>(origin, `/v1/me/library/loans/${loanId}/renew`, {
    method: "POST",
    accessToken,
  });
}


