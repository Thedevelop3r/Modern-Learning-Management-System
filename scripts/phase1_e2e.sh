#!/usr/bin/env bash
# Phase 1 exit criterion against the running services: sign up, set up the
# structure, generate staff and student accounts (single and CSV), and walk
# temporary passwords and guardian access.
set -uo pipefail
PLATFORM=http://localhost:8081
MAILPIT=${MAILPIT:-http://localhost:8025}
SLUG=${SLUG:-e2e$(date +%s)}
API=http://$SLUG.modernlms.localhost:8080
PASS='correct horse battery staple'
NEW='a brand new password 42'
TMP=$(mktemp -d)
failures=0
started=$(date +%s)

ok() { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; failures=$((failures + 1)); }
check() { if [[ "$2" == "$3" ]]; then ok "$1"; else bad "$1 (got '$2', want '$3')"; fi; }
like() { if [[ "$2" == $3 ]]; then ok "$1 ($2)"; else bad "$1 (got '$2', want $3)"; fi; }
# req METHOD PATH TOKEN [BODY] [CONTENT-TYPE] -> $STATUS, $BODY
req() {
  local args=(-s -o "$TMP/body" -w '%{http_code}' -X "$1" "$API$2")
  [[ -n $3 ]] && args+=(-H "authorization: Bearer $3")
  [[ $# -ge 4 ]] && args+=(-H "content-type: ${5:-application/json}" --data-binary "$4")
  STATUS=$(curl "${args[@]}"); BODY=$(cat "$TMP/body")
}
login() { req POST /v1/auth/login "" "{\"login\":\"$1\",\"password\":\"$2\"}"; TOKEN=$(jq -r .access_token <<<"$BODY"); }
j() { jq -r "$1" <<<"$BODY"; }

echo "== Sign up and provision ($SLUG)"
code=$(curl -s -o "$TMP/signup" -w '%{http_code}' $PLATFORM/v1/signup -H 'content-type: application/json' -d "{
  \"organization\": {\"name\": \"Lahore Grammar E2E\", \"slug\": \"$SLUG\", \"kind\": \"school\",
                     \"country_code\": \"PK\", \"timezone\": \"Asia/Karachi\", \"default_locale\": \"en\",
                     \"size_band\": \"101-500\", \"contact_phone\": \"+92-42-1234567\"},
  \"admin\": {\"display_name\": \"Sara Khan\", \"email\": \"sara@$SLUG.edu.pk\", \"password\": \"$PASS\"},
  \"accept_terms\": true, \"accept_dpa\": true}")
check "signup accepted" "$code" 202
check "waits for email verification" "$(jq -r .status "$TMP/signup")" pending_verification
# The dev stack delivers mail to Mailpit; follow the link from its API.
token=""
for _ in $(seq 1 20); do
  id=$(curl -s "$MAILPIT/api/v1/search?query=to:sara@$SLUG.edu.pk" | jq -r '.messages[0].ID // empty')
  [[ -n $id ]] && token=$(curl -s "$MAILPIT/api/v1/message/$id" | jq -r .Text | grep -o 'token=[A-Za-z0-9_-]*' | head -1 | cut -d= -f2) && break
  sleep 0.5
done
like "verification email delivered" "${token:+yes}" 'yes'
code=$(curl -s -o "$TMP/verify" -w '%{http_code}' $PLATFORM/v1/signup/verify -H 'content-type: application/json' -d "{\"token\": \"$token\"}")
check "email verified" "$code" 200
code=$(curl -s -o /dev/null -w '%{http_code}' $PLATFORM/v1/signup/verify -H 'content-type: application/json' -d "{\"token\": \"$token\"}")
check "link works once" "$code" 422
for _ in $(seq 1 60); do
  state=$(curl -s $PLATFORM/v1/organizations/$SLUG/status | jq -r .status)
  [[ $state == active ]] && break; sleep 1
done
check "workspace provisioned" "$state" active
req GET /v1/public/tenant-config ""; check "tenant resolved by host" "$(j .slug)" "$SLUG"
login "sara@$SLUG.edu.pk" "$PASS"; check "owner signs in" "$STATUS" 200; OWNER=$TOKEN
req GET /v1/permissions "$OWNER"; all=$(j length)
req GET /v1/me "$OWNER"; check "owner holds all $all permissions" "$(j '.permissions | length')" "$all"

echo "== Organisation structure and templates"
req PATCH /v1/organization "$OWNER" '{"code": "lgs"}'; check "organisation code" "$(j .code)" LGS
req POST /v1/campuses "$OWNER" '{"code": "LHR", "name": "Lahore"}'; check "campus created" "$STATUS" 201; CAMPUS=$(j .id)
req POST /v1/departments "$OWNER" "{\"code\": \"SCI\", \"name\": \"Science\", \"campus_id\": \"$CAMPUS\"}"; check "department created" "$STATUS" 201; DEPT=$(j .id)
req POST /v1/programs "$OWNER" '{"code": "GR5", "name": "Grade 5"}'; check "program created" "$STATUS" 201
req PUT /v1/account-templates/staff "$OWNER" '{"id_pattern": "{ORG}-{DEPT}-{YYYY}-{SEQ:4}", "username_pattern": "{first}.{last}{n?}", "email_pattern": "{username}@lgs.edu.pk"}'
check "staff template saved" "$STATUS" 200
req PUT /v1/account-templates/student "$OWNER" '{"id_pattern": "{CAMPUS}{YY}{PROGRAM}{SEQ:4}", "username_pattern": "{first}.{last}{n?}"}'
check "student template saved" "$STATUS" 200
req POST /v1/account-templates/staff/preview "$OWNER" "{\"first_name\": \"Ali\", \"last_name\": \"Raza\", \"department_id\": \"$DEPT\"}"
PREVIEW=$(j .id); like "staff preview" "$PREVIEW" 'LGS-SCI-20??-0001'

echo "== Staff account and temporary password"
req POST /v1/staff "$OWNER" "{\"first_name\": \"Ali\", \"last_name\": \"Raza\", \"department_id\": \"$DEPT\", \"roles\": [{\"role\": \"teacher\"}]}"
check "staff created" "$STATUS" 201
check "ID matches the preview" "$(j .staff.staff_id)" "$PREVIEW"
check "generated username" "$(j .staff.username)" ali.raza
check "generated email" "$(j .staff.email)" ali.raza@lgs.edu.pk
TEMP=$(j .temporary_password)
login ali.raza "$TEMP"; check "staff signs in by username" "$STATUS" 200; check "password change required" "$(j .must_change_password)" true
req GET /v1/campuses "$TOKEN"; check "blocked until the password changes" "$STATUS" 403
req POST /v1/auth/change-password "$TOKEN" "{\"current_password\": \"$TEMP\", \"new_password\": \"$NEW\"}"; check "password changed" "$STATUS" 204
login ali.raza "$NEW"; check "signs in with the new password" "$(j .must_change_password)" false
req GET /v1/campuses "$TOKEN"; check "teacher can now view the structure" "$STATUS" 200

echo "== Staff CSV import"
STAFF_CSV=$'first_name,last_name,department,roles\nHina,Shah,SCI,teacher\nOmar,Farooq,sci,\n'
req POST '/v1/staff/import?dry_run=true' "$OWNER" "$STAFF_CSV" text/csv
check "preview not committed" "$(j .committed)" false
PREVIEW_IDS=$(j '[.rows[].staff.staff_id] | join(",")'); like "preview IDs" "$PREVIEW_IDS" 'LGS-SCI-20??-0002,LGS-SCI-20??-0003'
req POST '/v1/staff/import?dry_run=false' "$OWNER" "$STAFF_CSV" text/csv
check "import committed" "$(j .committed)" true
check "committed IDs match the preview" "$(j '[.rows[].staff.staff_id] | join(",")')" "$PREVIEW_IDS"
check "temporary passwords returned" "$(j '[.rows[].temporary_password | select(length == 16)] | length')" 2

echo "== Students and guardians"
ZOYA="\"first_name\": \"Zoya\", \"last_name\": \"Khan\", \"date_of_birth\": \"2016-05-20\", \"campus_id\": \"$CAMPUS\", \"program_id\": \"$(req GET /v1/programs "$OWNER"; j '.[0].id')\""
req POST /v1/students "$OWNER" "{$ZOYA}"; check "minor refused without a guardian" "$STATUS" 422
req POST /v1/students "$OWNER" "{$ZOYA, \"guardians\": [{\"first_name\": \"Ayesha\", \"last_name\": \"Khan\", \"email\": \"ayesha.$SLUG@example.com\", \"relationship\": \"mother\", \"consent_recorded\": true}]}"
check "minor admitted with a consenting guardian" "$STATUS" 201
like "student ID" "$(j .student.student_id)" 'LHR??GR50001'
check "student is a minor" "$(j .student.minor)" true
GUARDIAN=$(j .new_guardians[0].username); GTEMP=$(j .new_guardians[0].temporary_password)
check "guardian username" "$GUARDIAN" ayesha.khan
login "$GUARDIAN" "$GTEMP"; req POST /v1/auth/change-password "$TOKEN" "{\"current_password\": \"$GTEMP\", \"new_password\": \"$NEW\"}"
check "guardian replaces the temporary password" "$STATUS" 204
login "$GUARDIAN" "$NEW"; GTOKEN=$TOKEN
req GET /v1/me/students "$GTOKEN"; check "guardian sees their child" "$(j '[.[].first_name] | join(",")')" Zoya
req GET /v1/students "$GTOKEN"; check "guardian cannot list all students" "$STATUS" 403

echo "== Student CSV import"
STUDENT_CSV="first_name,last_name,date_of_birth,campus,program,guardian_first_name,guardian_last_name,guardian_email,guardian_relationship,guardian_consent
Omar,Khan,2018-03-01,LHR,GR5,Ayesha,Khan,AYESHA.$SLUG@example.com,mother,yes
Hamza,Ali,2000-01-31,LHR,GR5,,,,,
"
req POST '/v1/students/import?dry_run=true' "$OWNER" "$STUDENT_CSV" text/csv
check "preview not committed" "$(j .committed)" false
check "no row errors" "$(j '[.rows[].errors[]] | length')" 0
check "sibling links the existing guardian" "$(j '[.rows[].new_guardians | length] | join(",")')" 0,0
req POST '/v1/students/import?dry_run=false' "$OWNER" "$STUDENT_CSV" text/csv
check "import committed" "$(j .committed)" true
like "imported student IDs" "$(j '[.rows[].student.student_id] | join(",")')" 'LHR??GR50002,LHR??GR50003'
req GET /v1/me/students "$GTOKEN"; check "guardian now sees both children" "$(j '[.[].first_name] | join(",")')" Omar,Zoya

echo "== Totals and audit"
req GET /v1/staff "$OWNER"; check "staff accounts" "$(j length)" 3
req GET /v1/students "$OWNER"; check "student accounts" "$(j length)" 3
req GET '/v1/audit-log?limit=200' "$OWNER"
for pair in staff.created:3 staff.imported:1 student.admitted:3 students.imported:1 guardian.created:1 user.password_changed:2; do
  check "audit $pair" "$(j "[.[] | select(.action == \"${pair%%:*}\")] | length")" "${pair##*:}"
done

echo "== $((failures)) failure(s) in $(( $(date +%s) - started ))s"
exit $failures
