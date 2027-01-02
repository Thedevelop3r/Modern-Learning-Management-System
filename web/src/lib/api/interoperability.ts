import { apiRequest } from "./http";

export interface LtiTool {
  id: string;
  name: string;
  client_id: string;
  oidc_login_url: string;
  launch_url: string;
  jwks_url: string | null;
  deployment_id: string;
  enabled: boolean;
  created_at: string;
}

export interface ScormPackage {
  id: string;
  course_id: string;
  title: string;
  version: "1.2" | "2004";
  storage_key: string;
  launch_path: string;
  created_at: string;
}

export function listLtiTools(origin: string, accessToken: string): Promise<LtiTool[]> {
  return apiRequest<LtiTool[]>(origin, "/v1/lti/tools", { accessToken });
}

export function createLtiTool(
  origin: string,
  accessToken: string,
  body: {
    name: string;
    client_id: string;
    oidc_login_url: string;
    launch_url: string;
    jwks_url?: string;
    deployment_id?: string;
    enabled?: boolean;
  },
): Promise<LtiTool> {
  return apiRequest<LtiTool>(origin, "/v1/lti/tools", {
    method: "POST",
    accessToken,
    body,
  });
}

export function deleteLtiTool(origin: string, accessToken: string, id: string): Promise<void> {
  return apiRequest<void>(origin, `/v1/lti/tools/${id}`, {
    method: "DELETE",
    accessToken,
  });
}

export function listCourseScorm(
  origin: string,
  accessToken: string,
  courseId: string,
): Promise<ScormPackage[]> {
  return apiRequest<ScormPackage[]>(origin, `/v1/courses/${courseId}/scorm`, { accessToken });
}

export function createCourseScorm(
  origin: string,
  accessToken: string,
  courseId: string,
  body: { title: string; version?: "1.2" | "2004"; launch_path?: string },
): Promise<{ package: ScormPackage; upload_url: string }> {
  return apiRequest(origin, `/v1/courses/${courseId}/scorm`, {
    method: "POST",
    accessToken,
    body,
  });
}

export interface LtiLaunchPayload {
  oidc_login_url: string;
  target_link_uri: string;
  client_id: string;
  lti_deployment_id: string;
  login_hint: string;
  lti_message_hint: string;
}

export function launchLtiTool(
  origin: string,
  accessToken: string,
  toolId: string,
): Promise<LtiLaunchPayload> {
  return apiRequest<LtiLaunchPayload>(origin, `/v1/lti/tools/${toolId}/launch`, {
    method: "POST",
    accessToken,
  });
}

