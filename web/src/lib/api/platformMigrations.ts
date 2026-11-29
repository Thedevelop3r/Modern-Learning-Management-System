import { apiRequest } from "./http";
import type { MigrationsDashboard } from "./types";

/** Control-database migration status, plus which tenant databases are behind. */
export function getMigrationsStatus(
  origin: string,
  accessToken: string,
): Promise<MigrationsDashboard> {
  return apiRequest<MigrationsDashboard>(origin, "/v1/platform/migrations", { accessToken });
}
