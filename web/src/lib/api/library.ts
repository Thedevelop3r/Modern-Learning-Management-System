import { apiRequest } from "./http";
import type { IssueBody, ItemBody, ItemUpdateBody, LibraryItem, Loan } from "./types";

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

export function myLoans(origin: string, accessToken: string): Promise<Loan[]> {
  return apiRequest<Loan[]>(origin, "/v1/me/library/loans", { accessToken });
}
