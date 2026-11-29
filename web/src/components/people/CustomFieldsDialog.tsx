"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { putStaffValues, putStudentValues, staffValues, studentValues } from "@/lib/api/customFields";
import { ApiError } from "@/lib/api/http";

type SubjectType = "staff" | "student";

export default function CustomFieldsDialog({
  subjectType,
  userId,
  displayName,
  onClose,
}: {
  subjectType: SubjectType;
  userId: string;
  displayName: string;
  onClose: () => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [edits, setEdits] = useState<Record<string, string>>({});

  const valuesQuery = useQuery({
    queryKey: ["custom-field-values", subjectType, userId, accessToken],
    queryFn: () =>
      subjectType === "staff"
        ? staffValues(clientApiOrigin(), accessToken as string, userId)
        : studentValues(clientApiOrigin(), accessToken as string, userId),
    enabled: !!accessToken,
  });

  const saveMutation = useMutation({
    mutationFn: () => {
      const values = (valuesQuery.data ?? [])
        .map((field) => ({
          definition_id: field.definition_id,
          value: edits[field.definition_id] ?? field.value ?? "",
        }))
        .filter((v) => v.value !== "");
      const body = { values };
      return subjectType === "staff"
        ? putStaffValues(clientApiOrigin(), accessToken as string, userId, body)
        : putStudentValues(clientApiOrigin(), accessToken as string, userId, body);
    },
    onSuccess: () => {
      showToast("Custom fields saved.", "success");
      queryClient.invalidateQueries({ queryKey: ["custom-field-values", subjectType, userId] });
      onClose();
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not save these custom fields.",
        "error",
      );
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{displayName}&apos;s custom fields</DialogTitle>
      <DialogContent>
        {valuesQuery.isPending ? (
          <Typography variant="body2" color="text.secondary">
            Loading…
          </Typography>
        ) : valuesQuery.error ? (
          <Typography variant="body2" color="error">
            {(valuesQuery.error as Error).message}
          </Typography>
        ) : !valuesQuery.data || valuesQuery.data.length === 0 ? (
          <Typography variant="body2" color="text.secondary">
            No custom fields defined yet for {subjectType === "staff" ? "staff" : "students"}.
          </Typography>
        ) : (
          <Stack spacing={2} sx={{ mt: 1 }}>
            {valuesQuery.data.map((field) => {
              const current = edits[field.definition_id] ?? field.value ?? "";
              const onChange = (value: string) =>
                setEdits((e) => ({ ...e, [field.definition_id]: value }));

              if (field.field_type === "select") {
                return (
                  <TextField
                    key={field.definition_id}
                    select
                    label={field.label}
                    size="small"
                    value={current}
                    onChange={(e) => onChange(e.target.value)}
                  >
                    <MenuItem value="">—</MenuItem>
                    {field.options?.map((option) => (
                      <MenuItem key={option} value={option}>
                        {option}
                      </MenuItem>
                    ))}
                  </TextField>
                );
              }

              return (
                <TextField
                  key={field.definition_id}
                  label={field.label}
                  size="small"
                  type={field.field_type === "number" ? "number" : field.field_type === "date" ? "date" : "text"}
                  value={current}
                  onChange={(e) => onChange(e.target.value)}
                  InputLabelProps={field.field_type === "date" ? { shrink: true } : undefined}
                />
              );
            })}
          </Stack>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
        <Button
          variant="contained"
          disabled={saveMutation.isPending || !valuesQuery.data?.length}
          onClick={() => saveMutation.mutate()}
        >
          Save
        </Button>
      </DialogActions>
    </Dialog>
  );
}
