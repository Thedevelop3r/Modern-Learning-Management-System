import { apiRequest } from "./http";

export interface MessagingChannelSettings {
  sms_enabled: boolean;
  twilio_account_sid: string | null;
  has_twilio_auth_token: boolean;
  twilio_from_number: string | null;
  whatsapp_enabled: boolean;
  whatsapp_phone_number_id: string | null;
  has_whatsapp_access_token: boolean;
}

export function getMessagingChannels(
  origin: string,
  accessToken: string,
): Promise<MessagingChannelSettings> {
  return apiRequest<MessagingChannelSettings>(origin, "/v1/settings/messaging-channels", {
    accessToken,
  });
}

export function updateMessagingChannels(
  origin: string,
  accessToken: string,
  body: {
    sms_enabled: boolean;
    twilio_account_sid?: string;
    twilio_auth_token?: string;
    twilio_from_number?: string;
    whatsapp_enabled: boolean;
    whatsapp_phone_number_id?: string;
    whatsapp_access_token?: string;
  },
): Promise<MessagingChannelSettings> {
  return apiRequest<MessagingChannelSettings>(origin, "/v1/settings/messaging-channels", {
    method: "PUT",
    accessToken,
    body,
  });
}

export function testMessagingChannel(
  origin: string,
  accessToken: string,
  body: { channel: "sms" | "whatsapp"; to: string; message?: string },
): Promise<{ channel: string; to: string }> {
  return apiRequest<{ channel: string; to: string }>(
    origin,
    "/v1/settings/messaging-channels/test",
    {
      method: "POST",
      accessToken,
      body,
    },
  );
}
