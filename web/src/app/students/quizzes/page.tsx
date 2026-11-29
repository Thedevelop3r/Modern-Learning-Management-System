"use client";

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import GlassCard from "@/components/ui/GlassCard";
import DataTable, { type DataTableColumn } from "@/components/ui/DataTable";
import QuizAttemptDialog from "@/components/quizzes/QuizAttemptDialog";
import { useAuth } from "@/lib/auth/AuthContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { myQuizzes } from "@/lib/api/quizzes";
import type { MyQuiz } from "@/lib/api/types";

export default function StudentQuizzesPage() {
  const { accessToken } = useAuth();
  const [attempting, setAttempting] = useState<MyQuiz | null>(null);

  const quizzesQuery = useQuery({
    queryKey: ["my-quizzes", accessToken],
    queryFn: () => myQuizzes(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
  });

  const columns: DataTableColumn<MyQuiz>[] = [
    { key: "title", header: "Quiz", render: (q) => q.title },
    { key: "course", header: "Course", render: (q) => `${q.course_code} (${q.section_code})` },
    { key: "due", header: "Due", render: (q) => (q.due_at ? q.due_at.slice(0, 10) : "—") },
    {
      key: "attempts",
      header: "Attempts",
      render: (q) => `${q.attempts_used}${q.max_attempts ? ` / ${q.max_attempts}` : ""}`,
    },
    { key: "best", header: "Best score", render: (q) => q.best_score ?? "—" },
    {
      key: "action",
      header: "",
      align: "right",
      render: (q) => (
        <Button size="small" onClick={() => setAttempting(q)}>
          {q.attempts_used > 0 ? "Resume / retry" : "Start"}
        </Button>
      ),
    },
  ];

  return (
    <Stack spacing={3}>
      <Stack>
        <Typography variant="h5" sx={{ fontWeight: 700 }}>
          Quizzes
        </Typography>
        <Typography variant="body2" color="text.secondary">
          Quizzes across your active enrolments, soonest due first.
        </Typography>
      </Stack>

      <GlassCard sx={{ p: { xs: 2, md: 3 } }}>
        <DataTable
          columns={columns}
          rows={quizzesQuery.data}
          rowKey={(q) => q.id}
          isLoading={quizzesQuery.isPending}
          error={quizzesQuery.error as Error | null}
          onRetry={() => quizzesQuery.refetch()}
          emptyMessage="No quizzes yet."
        />
      </GlassCard>

      {attempting ? <QuizAttemptDialog quiz={attempting} onClose={() => setAttempting(null)} /> : null}
    </Stack>
  );
}
