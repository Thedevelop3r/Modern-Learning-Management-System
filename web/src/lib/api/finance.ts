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

export type PaymentProvider = "stripe" | "payfast" | "jazzcash" | "easypaisa" | "bank_transfer";

export interface PaymentGatewayConfig {
  provider: PaymentProvider;
  enabled: boolean;
  public_key: string | null;
  has_secret_key: boolean;
  has_webhook_secret: boolean;
  currency: string;
  bank_instructions: string | null;
}

export interface PaymentSubmission {
  id: string;
  invoice_id: string;
  invoice_description: string;
  invoice_amount: number;
  student_name: string;
  provider: PaymentProvider;
  reference: string;
  receipt_url: string | null;
  note: string | null;
  status: "pending" | "approved" | "rejected";
  created_at: string;
}

export function listPaymentGateways(
  origin: string,
  accessToken: string,
): Promise<PaymentGatewayConfig[]> {
  return apiRequest<PaymentGatewayConfig[]>(origin, "/v1/finance/payment-gateways", {
    accessToken,
  });
}

export function upsertPaymentGateway(
  origin: string,
  accessToken: string,
  provider: PaymentProvider,
  body: {
    enabled: boolean;
    public_key?: string;
    secret_key?: string;
    webhook_secret?: string;
    currency?: string;
    bank_instructions?: string;
  },
): Promise<PaymentGatewayConfig> {
  return apiRequest<PaymentGatewayConfig>(origin, `/v1/finance/payment-gateways/${provider}`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function listPaymentSubmissions(
  origin: string,
  accessToken: string,
): Promise<PaymentSubmission[]> {
  return apiRequest<PaymentSubmission[]>(origin, "/v1/finance/payment-submissions", {
    accessToken,
  });
}

export function approvePaymentSubmission(
  origin: string,
  accessToken: string,
  id: string,
): Promise<{ id: string; invoice_id: string; status: string }> {
  return apiRequest(origin, `/v1/finance/payment-submissions/${id}/approve`, {
    method: "POST",
    accessToken,
  });
}

export function rejectPaymentSubmission(
  origin: string,
  accessToken: string,
  id: string,
): Promise<{ id: string; status: string }> {
  return apiRequest(origin, `/v1/finance/payment-submissions/${id}/reject`, {
    method: "POST",
    accessToken,
  });
}

export interface ActivePaymentGateway {
  provider: PaymentProvider;
  currency: string;
  bank_instructions: string | null;
}

export interface CheckoutResponse {
  submission_id: string;
  provider: PaymentProvider;
  reference: string;
  checkout_url: string | null;
  bank_instructions: string | null;
}

export function listActivePaymentGateways(
  origin: string,
  accessToken: string,
): Promise<ActivePaymentGateway[]> {
  return apiRequest<ActivePaymentGateway[]>(origin, "/v1/finance/payment-gateways/active", {
    accessToken,
  });
}

export function createInvoiceCheckout(
  origin: string,
  accessToken: string,
  invoiceId: string,
  body: { provider: PaymentProvider; return_url?: string },
): Promise<CheckoutResponse> {
  return apiRequest<CheckoutResponse>(origin, `/v1/invoices/${invoiceId}/checkout`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function submitInvoiceReceipt(
  origin: string,
  accessToken: string,
  invoiceId: string,
  body: { reference: string; receipt_url?: string; note?: string },
): Promise<{ id: string; status: string }> {
  return apiRequest(origin, `/v1/invoices/${invoiceId}/receipt`, {
    method: "POST",
    accessToken,
    body,
  });
}


