"use client";

import CalendarPageView from "@/components/calendar/CalendarPageView";

export default function StaffCalendarPage() {
  return (
    <CalendarPageView
      subtitle="Your timetable slots, exams you invigilate, live classes, and meetings — 30 days back to 180 days ahead."
      filterKinds={["class", "exam", "live_session", "meeting"]}
      emptyMessage="No classes, exams, live sessions, or meetings scheduled in this window."
    />
  );
}
