"use client";

import CalendarPageView from "@/components/calendar/CalendarPageView";

export default function GuardianCalendarPage() {
  return (
    <CalendarPageView
      subtitle="Your children's scheduled exams, parent-teacher meetings, and school holidays — 30 days back to 180 days ahead."
      filterKinds={["exam", "meeting", "holiday"]}
      emptyMessage="No exams, meetings, or school events in this window."
    />
  );
}
