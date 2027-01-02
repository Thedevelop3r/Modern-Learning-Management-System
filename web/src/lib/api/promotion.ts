import { apiRequest } from "./http";
import type {
  ProgramLevel,
  ProgramLevelBody,
  PromotionRecord,
  PromotionRule,
  PromotionRuleBody,
} from "./types";

export function listProgramLevels(
  origin: string,
  accessToken: string,
  programId: string,
): Promise<ProgramLevel[]> {
  return apiRequest<ProgramLevel[]>(origin, `/v1/programs/${programId}/levels`, { accessToken });
}

export function createProgramLevel(
  origin: string,
  accessToken: string,
  programId: string,
  body: ProgramLevelBody,
): Promise<ProgramLevel> {
  return apiRequest<ProgramLevel>(origin, `/v1/programs/${programId}/levels`, {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteProgramLevel(
  origin: string,
  accessToken: string,
  programId: string,
  levelId: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/programs/${programId}/levels/${levelId}`, {
    method: "DELETE",
    accessToken,
  });
}

export function getPromotionRule(
  origin: string,
  accessToken: string,
  levelId: string,
): Promise<PromotionRule> {
  return apiRequest<PromotionRule>(origin, `/v1/program-levels/${levelId}/promotion-rule`, {
    accessToken,
  });
}

export function setPromotionRule(
  origin: string,
  accessToken: string,
  levelId: string,
  body: PromotionRuleBody,
): Promise<PromotionRule> {
  return apiRequest<PromotionRule>(origin, `/v1/program-levels/${levelId}/promotion-rule`, {
    method: "PUT",
    accessToken,
    body,
  });
}

export function promoteLevel(
  origin: string,
  accessToken: string,
  levelId: string,
  termId: string,
): Promise<PromotionRecord[]> {
  return apiRequest<PromotionRecord[]>(origin, `/v1/program-levels/${levelId}/promote`, {
    method: "POST",
    accessToken,
    searchParams: { term_id: termId },
  });
}

export function myPromotionHistory(
  origin: string,
  accessToken: string,
): Promise<PromotionRecord[]> {
  return apiRequest<PromotionRecord[]>(origin, "/v1/me/promotion-history", { accessToken });
}

