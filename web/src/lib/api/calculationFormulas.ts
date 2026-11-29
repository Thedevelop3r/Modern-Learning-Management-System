import { apiRequest } from "./http";
import type { CalculationFormula, CalculationFormulaBody } from "./types";

export function listCalculationFormulas(
  origin: string,
  accessToken: string,
): Promise<CalculationFormula[]> {
  return apiRequest<CalculationFormula[]>(origin, "/v1/calculation-formulas", { accessToken });
}

export function createCalculationFormula(
  origin: string,
  accessToken: string,
  body: CalculationFormulaBody,
): Promise<CalculationFormula> {
  return apiRequest<CalculationFormula>(origin, "/v1/calculation-formulas", {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteCalculationFormula(
  origin: string,
  accessToken: string,
  id: string,
): Promise<void> {
  return apiRequest<void>(origin, `/v1/calculation-formulas/${id}`, {
    method: "DELETE",
    accessToken,
  });
}
