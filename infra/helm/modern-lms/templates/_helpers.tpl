{{- define "modern-lms.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "modern-lms.fullname" -}}
{{- printf "%s-%s" .Release.Name (include "modern-lms.name" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "modern-lms.labels" -}}
app.kubernetes.io/name: {{ include "modern-lms.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{- define "modern-lms.commonEnv" -}}
- name: MLMS_ENVIRONMENT
  value: {{ .Values.global.environment | quote }}
- name: MLMS_DEPLOYMENT__MODE
  value: {{ .Values.global.deploymentMode | default "multi_tenant" | quote }}
- name: MLMS_PLATFORM_DOMAIN
  value: {{ .Values.global.platformDomain | quote }}
- name: MLMS_TENANT_DATABASES__HOST
  value: {{ .Values.external.tenantDatabasesHost | quote }}
- name: MLMS_OBJECT_STORAGE__ENDPOINT
  value: {{ .Values.external.objectStorageEndpoint | quote }}
- name: MLMS_OBJECT_STORAGE__REGION
  value: {{ .Values.external.objectStorageRegion | quote }}
- name: MLMS_OBJECT_STORAGE__BUCKET_PREFIX
  value: {{ .Values.external.objectStorageBucketPrefix | quote }}
- name: MLMS_REDIS__URL
  value: {{ .Values.external.redisUrl | quote }}
{{- end -}}
