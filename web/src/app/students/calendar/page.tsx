"use client";

import CalendarPageView from "@/components/calendar/CalendarPageView";
import { useI18n } from "@/lib/i18n";

export default function StudentCalendarPage() {
  const { t } = useI18n();
  return (
    <CalendarPageView
      title={t("students.calendar.title")}
      subtitle={t("students.calendar.subtitle")}
      filterKinds={["class", "live_session", "assignment", "quiz", "exam"]}
    />
  );
}
