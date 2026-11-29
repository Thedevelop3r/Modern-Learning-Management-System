#!/usr/bin/env python3
"""Seeds a demo organisation into a running local stack, for screenshots and demos.

Start the stack first:

    docker compose -f infra/docker/compose.yaml --profile app up -d --build

Then run:

    python scripts/seed_demo.py            # slug "greenfield"
    SLUG=myschool python scripts/seed_demo.py

It signs an organisation up through platform-api, follows the verification
email in Mailpit, waits for provisioning, then fills the organisation with
staff, students, a guardian, courses, a timetable, coursework, attendance,
announcements, library items, fees, a live class and chat messages.

Every account it creates gets the same local-only demo password, below.
Never run this against anything but your own machine.

Standard library only: no pip install needed.
"""

import datetime as dt
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request

SLUG = os.environ.get("SLUG", "greenfield")
PLATFORM = os.environ.get("PLATFORM_API", "http://localhost:8081")
LMS = os.environ.get("LMS_API", "http://localhost:8080")
MAILPIT = os.environ.get("MAILPIT", "http://localhost:8025")
PLATFORM_DOMAIN = os.environ.get("PLATFORM_DOMAIN", "modernlms.localhost")
# Local demo stack only.
PASSWORD = "Demo-pass-2026!"
TENANT_HOST = f"{SLUG}.{PLATFORM_DOMAIN}"
TODAY = dt.date.today()


def call(method, url, token=None, body=None, host=None, raw=None, content_type="application/json"):
    data = None
    headers = {"Accept": "application/json"}
    if raw is not None:
        data = raw.encode()
        headers["Content-Type"] = content_type
    elif body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if host:
        headers["Host"] = host
    req = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            text = resp.read().decode()
            return resp.status, (json.loads(text) if text else None)
    except urllib.error.HTTPError as err:
        text = err.read().decode()
        try:
            return err.code, json.loads(text)
        except ValueError:
            return err.code, text


def lms(method, path, token=None, body=None, **kw):
    return call(method, LMS + path, token, body, host=TENANT_HOST, **kw)


def must(result, what, ok=(200, 201, 202, 204)):
    status, body = result
    if status not in ok:
        sys.exit(f"{what} failed: {status} {body}")
    return body


def login(username, password):
    return lms("POST", "/v1/auth/login", body={"login": username, "password": password})


def activate(username, temporary):
    """Signs in with a temporary password and replaces it with the demo password."""
    status, session = login(username, temporary)
    must((status, session), f"sign in as {username}")
    must(
        lms("POST", "/v1/auth/change-password", session["access_token"],
            {"current_password": temporary, "new_password": PASSWORD}),
        f"change password for {username}",
    )
    status, session = login(username, PASSWORD)
    return must((status, session), f"sign in again as {username}")["access_token"]


def days(n):
    return (TODAY + dt.timedelta(days=n)).isoformat()


def at(n, hour):
    return f"{days(n)}T{hour:02d}:00:00Z"


def signup():
    email = f"sara@{SLUG}.edu.pk"
    status, body = call("GET", f"{PLATFORM}/v1/signup/slug-availability?slug={SLUG}")
    if status == 200 and body and body.get("available") is False:
        print(f"'{SLUG}' already exists; reusing it")
        return email
    must(call("POST", f"{PLATFORM}/v1/signup", body={
        "organization": {
            "name": "Greenfield Academy", "slug": SLUG, "kind": "school",
            "country_code": "PK", "timezone": "Asia/Karachi", "default_locale": "en",
            "size_band": "101-500", "contact_phone": "+92-42-1234567",
        },
        "admin": {"display_name": "Sara Khan", "email": email, "password": PASSWORD},
        "accept_terms": True, "accept_dpa": True,
    }), "signup")
    token = None
    for _ in range(30):
        _, found = call("GET", f"{MAILPIT}/api/v1/search?query=to:{email}")
        messages = (found or {}).get("messages") or []
        if messages:
            _, message = call("GET", f"{MAILPIT}/api/v1/message/{messages[0]['ID']}")
            match = re.search(r"token=([A-Za-z0-9_-]+)", message.get("Text", ""))
            if match:
                token = match.group(1)
                break
        time.sleep(1)
    if not token:
        sys.exit("no verification email arrived in Mailpit")
    must(call("POST", f"{PLATFORM}/v1/signup/verify", body={"token": token}), "verify")
    for _ in range(60):
        _, state = call("GET", f"{PLATFORM}/v1/organizations/{SLUG}/status")
        if state and state.get("status") == "active":
            return email
        time.sleep(1)
    sys.exit("provisioning did not finish in 60 s")


def main():
    owner_email = signup()
    status, session = login(owner_email, PASSWORD)
    owner = must((status, session), "owner sign-in")["access_token"]
    print(f"organisation '{SLUG}' is active")

    # Structure
    lms("PATCH", "/v1/organization", owner, {"code": "GFA"})
    campus = must(lms("POST", "/v1/campuses", owner, {"code": "LHR", "name": "Lahore Main Campus"}), "campus")["id"]
    depts = {}
    for code, name in [("SCI", "Science"), ("CS", "Computer Science"), ("ENG", "English"), ("MTH", "Mathematics")]:
        depts[code] = must(lms("POST", "/v1/departments", owner,
                               {"code": code, "name": name, "campus_id": campus}), f"department {code}")["id"]
    program = must(lms("POST", "/v1/programs", owner, {"code": "GR10", "name": "Grade 10"}), "program")["id"]
    must(lms("PUT", "/v1/account-templates/staff", owner, {
        "id_pattern": "{ORG}-{DEPT}-{YYYY}-{SEQ:4}", "username_pattern": "{first}.{last}{n?}",
        "email_pattern": "{username}@greenfield.edu.pk"}), "staff template")
    must(lms("PUT", "/v1/account-templates/student", owner, {
        "id_pattern": "{CAMPUS}{YY}{PROGRAM}{SEQ:4}", "username_pattern": "{first}.{last}{n?}"}), "student template")

    # Academic calendar
    year = must(lms("POST", "/v1/academic-years", owner, {
        "name": f"{TODAY.year}-{(TODAY.year + 1) % 100:02d}", "starts_on": f"{TODAY.year}-08-01",
        "ends_on": f"{TODAY.year + 1}-06-30", "is_current": True}), "academic year")["id"]
    term = must(lms("POST", f"/v1/academic-years/{year}/terms", owner, {
        "name": "Fall", "starts_on": f"{TODAY.year}-08-01", "ends_on": f"{TODAY.year}-12-20"}), "term")["id"]
    lms("POST", "/v1/holidays", owner, {"name": "Quaid-e-Azam Day", "starts_on": f"{TODAY.year}-12-25",
                                       "ends_on": f"{TODAY.year}-12-25", "recurring_yearly": True})

    # Staff
    teachers = {}
    for first, last, dept in [("Ali", "Raza", "CS"), ("Hina", "Shah", "SCI"),
                              ("Omar", "Farooq", "MTH"), ("Mariam", "Siddiqui", "ENG")]:
        made = must(lms("POST", "/v1/staff", owner, {
            "first_name": first, "last_name": last, "department_id": depts[dept],
            "roles": [{"role": "teacher"}]}), f"staff {first}")
        teachers[first] = {"user_id": made["staff"]["user_id"], "username": made["staff"]["username"],
                           "temp": made["temporary_password"]}
    ali_token = activate(teachers["Ali"]["username"], teachers["Ali"]["temp"])

    # Students (one minor, with a guardian)
    students = []
    roster = [("Zara", "Khan"), ("Ahmed", "Ali"), ("Fatima", "Noor"), ("Basit", "Hussain"),
              ("Ayesha", "Malik"), ("Usman", "Tariq"), ("Sana", "Iqbal"), ("Hamza", "Javed"),
              ("Mahnoor", "Butt"), ("Daniyal", "Qureshi")]
    for first, last in roster:
        made = must(lms("POST", "/v1/students", owner, {
            "first_name": first, "last_name": last, "date_of_birth": "2005-04-12",
            "campus_id": campus, "program_id": program}), f"student {first}")
        students.append({"first": first, "user_id": made["student"]["user_id"],
                         "username": made["student"]["username"], "temp": made["temporary_password"]})
    minor = must(lms("POST", "/v1/students", owner, {
        "first_name": "Inaya", "last_name": "Khan", "date_of_birth": "2014-09-01",
        "campus_id": campus, "program_id": program,
        "guardians": [{"first_name": "Ayesha", "last_name": "Khan", "email": f"ayesha@{SLUG}.example.com",
                       "relationship": "mother", "consent_recorded": True}]}), "minor student")
    guardian = minor["new_guardians"][0]
    activate(guardian["username"], guardian["temporary_password"])
    zara_token = activate(students[0]["username"], students[0]["temp"])

    # Courses, offerings, sections
    sections = {}
    for code, title, dept, teacher in [("CS101", "Programming Fundamentals", "CS", "Ali"),
                                       ("PHY201", "Physics", "SCI", "Hina"),
                                       ("MTH110", "Algebra II", "MTH", "Omar"),
                                       ("ENG105", "English Literature", "ENG", "Mariam")]:
        course = must(lms("POST", "/v1/courses", owner, {
            "code": code, "title": title, "department_id": depts[dept]}), f"course {code}")["id"]
        lms("POST", f"/v1/programs/{program}/courses", owner, {"course_id": course})
        offering = must(lms("POST", "/v1/offerings", owner, {"course_id": course, "term_id": term}), "offering")["id"]
        section = must(lms("POST", f"/v1/offerings/{offering}/sections", owner, {"code": "A"}), "section")["id"]
        sections[code] = section
        must(lms("POST", f"/v1/users/{teachers[teacher]['user_id']}/roles", owner,
                 {"role": "teacher", "scope_type": "section", "scope_id": section}), f"teacher for {code}")
        for student in students:
            lms("POST", f"/v1/sections/{section}/enrollments", owner, {"student_user_id": student["user_id"]})

    for (code, day, start, end, room) in [("CS101", 1, "09:00", "09:45", "Lab 2"), ("CS101", 3, "09:00", "09:45", "Lab 2"),
                                          ("PHY201", 1, "10:00", "10:45", "Room 12"), ("PHY201", 4, "10:00", "10:45", "Room 12"),
                                          ("MTH110", 2, "11:00", "11:45", "Room 7"), ("MTH110", 5, "11:00", "11:45", "Room 7"),
                                          ("ENG105", 2, "12:00", "12:45", "Room 3"), ("ENG105", 4, "12:00", "12:45", "Room 3")]:
        lms("POST", f"/v1/sections/{sections[code]}/timetable", owner,
            {"day_of_week": day, "starts_at": start, "ends_at": end, "location": room})

    # Content and coursework
    cs = sections["CS101"]
    module = must(lms("POST", f"/v1/sections/{cs}/modules", owner, {"title": "Week 1: Getting started"}), "module")["id"]
    lms("POST", f"/v1/modules/{module}/lessons", owner,
        {"title": "Welcome to CS101", "kind": "text", "body": "Welcome! This week we set up Python and write our first program."})
    lms("POST", f"/v1/modules/{module}/lessons", owner,
        {"title": "Variables and types", "kind": "text", "body": "Numbers, strings and booleans, with examples."})
    for code, title, due in [("CS101", "Lab 1: Hello, world", 3), ("CS101", "Lab 2: Loops", 10),
                             ("PHY201", "Motion problem set", 5), ("ENG105", "Essay: The Old Man and the Sea", 12)]:
        lms("POST", f"/v1/sections/{sections[code]}/assignments", owner, {"title": title, "due_at": at(due, 17)})
    for code, title, due in [("CS101", "Quiz 1: Python basics", 4), ("MTH110", "Quiz: Quadratics", 6)]:
        lms("POST", f"/v1/sections/{sections[code]}/quizzes", owner, {"title": title, "due_at": at(due, 12)})
    for code, title, day in [("CS101", "Midterm", 14), ("PHY201", "Midterm", 15), ("MTH110", "Midterm", 16)]:
        lms("POST", f"/v1/sections/{sections[code]}/exams", owner, {
            "title": title, "exam_date": days(day), "starts_at": "09:00", "ends_at": "11:00", "room": "Exam Hall"})

    # Attendance for the last few school days
    for back in (1, 2, 3, 6, 7):
        records = [{"student_user_id": s["user_id"], "status": "absent" if (i + back) % 7 == 0 else "present"}
                   for i, s in enumerate(students)]
        lms("PUT", f"/v1/sections/{cs}/attendance", owner, {"session_date": days(-back), "records": records})

    # Announcements, library, fees, live class, leave, chat
    lms("POST", "/v1/announcements", owner, {"scope_type": "organization", "title": "Welcome back to the Fall term",
                                             "body": "Classes start at 8:30. Please check your timetable."})
    lms("POST", "/v1/announcements", owner, {"scope_type": "organization", "title": "Parent-teacher meetings",
                                             "body": "Meetings run next Saturday from 10:00 to 13:00."})
    for title, kind, copies in [("Clean Code", "book", 3), ("A Brief History of Time", "book", 2),
                                ("Python Crash Course", "book", 5), ("Pakistan Studies", "book", 4)]:
        lms("POST", "/v1/library/items", owner, {"title": title, "kind": kind, "total_copies": copies})
    fee = must(lms("POST", "/v1/fee-structures", owner, {
        "term_id": term, "category": "Tuition", "amount": 25000, "due_on": days(14)}), "fee structure")
    lms("POST", f"/v1/fee-structures/{fee['id']}/generate-invoices", owner)
    lms("POST", f"/v1/sections/{cs}/live-sessions", owner, {
        "title": "CS101 live: debugging together", "starts_at": at(0, 0), "ends_at": at(1, 23),
        "recording_enabled": False})
    lms("POST", f"/v1/sections/{sections['PHY201']}/live-sessions", owner, {
        "title": "Physics revision", "starts_at": at(2, 10), "ends_at": at(2, 11), "recording_enabled": False})
    lms("POST", "/v1/me/leave-requests", zara_token, {"starts_on": days(5), "ends_on": days(6), "reason": "Family wedding"})
    status, conversation = lms("POST", "/v1/me/conversations", zara_token, {"recipient_user_id": teachers["Ali"]["user_id"]})
    if status in (200, 201):
        lms("POST", f"/v1/conversations/{conversation['id']}/messages", zara_token,
            {"body": "Assalam o Alaikum sir, is Lab 1 due on Thursday?"})
        lms("POST", f"/v1/conversations/{conversation['id']}/messages", ali_token,
            {"body": "Yes, Thursday 5 pm. Ask me in class if you get stuck."})

    print(json.dumps({
        "web": f"http://localhost:3000/?tenant={SLUG}",
        "owner": owner_email,
        "teacher": teachers["Ali"]["username"],
        "student": students[0]["username"],
        "guardian": guardian["username"],
        "platform_console": "http://localhost:3000/platform-login (mlmsadmin)",
        "password": "the PASSWORD constant in this script",
    }, indent=2))


if __name__ == "__main__":
    main()
