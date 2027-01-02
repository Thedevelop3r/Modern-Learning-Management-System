import { apiRequest } from "./http";
import type {
  DefaulterEntry,
  FeeStructure,
  FeeStructureBody,
  GeneratedInvoices,
  Invoice,
  InvoiceBody,
  InvoiceStatus,
  MarkPaidBody,
} from "./types";

export function listFeeStructures(
  origin: string,
  accessToken: string,
  termId?: string,
  programId?: string,
): Promise<FeeStructure[]> {
  return apiRequest<FeeStructure[]>(origin, "/v1/fee-structures", {
    accessToken,
    searchParams: { term_id: termId, program_id: programId },
  });
}

export function createFeeStructure(
  origin: string,
  accessToken: string,
  body: FeeStructureBody,
): Promise<FeeStructure> {
  return apiRequest<FeeStructure>(origin, "/v1/fee-structures", {
    method: "POST",
    accessToken,
    body,
  });
}

export function updateFeeStructure(
  origin: string,
  accessToken: string,
  id: string,
  body: FeeStructureBody,
): Promise<FeeStructure> {
  return apiRequest<FeeStructure>(origin, `/v1/fee-structures/${id}`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function deleteFeeStructure(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/fee-structures/${id}`, { method: "DELETE", accessToken });
}

export function generateInvoices(
  origin: string,
  accessToken: string,
  feeStructureId: string,
): Promise<GeneratedInvoices> {
  return apiRequest<GeneratedInvoices>(
    origin,
    `/v1/fee-structures/${feeStructureId}/generate-invoices`,
    { method: "POST", accessToken },
  );
}

export function listInvoices(
  origin: string,
  accessToken: string,
  filters: { studentId?: string; termId?: string; status?: InvoiceStatus } = {},
): Promise<Invoice[]> {
  return apiRequest<Invoice[]>(origin, "/v1/invoices", {
    accessToken,
    searchParams: {
      student_id: filters.studentId,
      term_id: filters.termId,
      status: filters.status,
    },
  });
}

export function createInvoice(
  origin: string,
  accessToken: string,
  body: InvoiceBody,
): Promise<Invoice> {
  return apiRequest<Invoice>(origin, "/v1/invoices", { method: "POST", accessToken, body });
}

export function markInvoicePaid(
  origin: string,
  accessToken: string,
  id: string,
  body: MarkPaidBody,
): Promise<Invoice> {
  return apiRequest<Invoice>(origin, `/v1/invoices/${id}/mark-paid`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function waiveInvoice(origin: string, accessToken: string, id: string): Promise<Invoice> {
  return apiRequest<Invoice>(origin, `/v1/invoices/${id}/waive`, { method: "POST", accessToken });
}

export function listDefaulters(
  origin: string,
  accessToken: string,
  termId?: string,
): Promise<DefaulterEntry[]> {
  return apiRequest<DefaulterEntry[]>(origin, "/v1/finance/defaulters", {
    accessToken,
    searchParams: { term_id: termId },
  });
}

export function myInvoices(origin: string, accessToken: string): Promise<Invoice[]> {
  return apiRequest<Invoice[]>(origin, "/v1/me/invoices", { accessToken });
}

export interface FeeReminderSettings {
  enabled: boolean;
  days_before_due: number[];
  remind_overdue_every_days: number;
}

export function getFeeReminderSettings(
  origin: string,
  accessToken: string,
): Promise<FeeReminderSettings> {
  return apiRequest<FeeReminderSettings>(origin, "/v1/finance/reminder-settings", { accessToken });
}

export function updateFeeReminderSettings(
  origin: string,
  accessToken: string,
  body: FeeReminderSettings,
): Promise<FeeReminderSettings> {
  return apiRequest<FeeReminderSettings>(origin, "/v1/finance/reminder-settings", {
    method: "PUT",
    accessToken,
    body,
  });
}
