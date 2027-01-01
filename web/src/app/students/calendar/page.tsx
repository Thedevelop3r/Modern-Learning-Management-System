"use client";

import CalendarPageView from "@/components/calendar/CalendarPageView";

export default function StudentCalendarPage() {
  return (
    <CalendarPageView
      subtitle="Classes, assignment and quiz deadlines, live classes, and exams — 30 days back to 180 days ahead."
      filterKinds={["class", "live_session", "assignment", "quiz", "exam"]}
    />
  );
}
