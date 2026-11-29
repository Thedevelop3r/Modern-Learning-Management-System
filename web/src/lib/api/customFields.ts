import { apiRequest } from "./http";
import type {
  CustomFieldDefinition,
  CustomFieldWithValue,
  DefinitionBody,
  PutValuesBody,
} from "./types";

export function listDefinitions(
  origin: string,
  accessToken: string,
  appliesTo: "staff" | "student",
): Promise<CustomFieldDefinition[]> {
  return apiRequest<CustomFieldDefinition[]>(origin, "/v1/custom-fields", {
    accessToken,
    searchParams: { applies_to: appliesTo },
  });
}

export function createDefinition(
  origin: string,
  accessToken: string,
  body: DefinitionBody,
): Promise<CustomFieldDefinition> {
  return apiRequest<CustomFieldDefinition>(origin, "/v1/custom-fields", {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteDefinition(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/custom-fields/${id}`, { method: "DELETE", accessToken });
}

export function staffValues(
  origin: string,
  accessToken: string,
  userId: string,
): Promise<CustomFieldWithValue[]> {
  return apiRequest<CustomFieldWithValue[]>(origin, `/v1/staff/${userId}/custom-fields`, {
    accessToken,
  });
}

export function putStaffValues(
  origin: string,
  accessToken: string,
  userId: string,
  body: PutValuesBody,
): Promise<CustomFieldWithValue[]> {
  return apiRequest<CustomFieldWithValue[]>(origin, `/v1/staff/${userId}/custom-fields`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function studentValues(
  origin: string,
  accessToken: string,
  userId: string,
): Promise<CustomFieldWithValue[]> {
  return apiRequest<CustomFieldWithValue[]>(origin, `/v1/students/${userId}/custom-fields`, {
    accessToken,
  });
}

export function putStudentValues(
  origin: string,
  accessToken: string,
  userId: string,
  body: PutValuesBody,
): Promise<CustomFieldWithValue[]> {
  return apiRequest<CustomFieldWithValue[]>(origin, `/v1/students/${userId}/custom-fields`, {
    method: "PUT",
    accessToken,
    body,
  });
}
