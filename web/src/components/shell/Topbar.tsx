"use client";

import Box from "@mui/material/Box";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import IconButton from "@mui/material/IconButton";
import Avatar from "@mui/material/Avatar";
import Tooltip from "@mui/material/Tooltip";
import DarkModeOutlinedIcon from "@mui/icons-material/DarkModeOutlined";
import LightModeOutlinedIcon from "@mui/icons-material/LightModeOutlined";
import NotificationsNoneOutlinedIcon from "@mui/icons-material/NotificationsNoneOutlined";
import { useColorMode } from "@/theme/ThemeRegistry";
import type { Persona } from "@/lib/personas";

export default function Topbar({ persona, title }: { persona: Persona; title: string }) {
  const { mode, toggle } = useColorMode();

  return (
    <Stack
      component="header"
      direction="row"
      alignItems="center"
      justifyContent="space-between"
      sx={(theme) => ({
        px: { xs: 2, md: 3 },
        py: 1.75,
        borderBottom: "1px solid",
        borderColor: theme.palette.divider,
        background: theme.palette.mode === "dark" ? "rgba(10,11,16,0.35)" : "rgba(255,255,255,0.45)",
        backdropFilter: "blur(16px)",
        position: "sticky",
        top: 0,
        zIndex: 10,
      })}
    >
      <Stack>
        <Typography variant="h6" sx={{ fontWeight: 700 }}>
          {title}
        </Typography>
        <Typography variant="caption" color="text.secondary">
          {persona.label} workspace
        </Typography>
      </Stack>

      <Stack direction="row" alignItems="center" spacing={1}>
        <Tooltip title="Notifications">
          <IconButton size="small">
            <NotificationsNoneOutlinedIcon fontSize="small" />
          </IconButton>
        </Tooltip>
        <Tooltip title={mode === "dark" ? "Switch to light mode" : "Switch to dark mode"}>
          <IconButton size="small" onClick={toggle}>
            {mode === "dark" ? (
              <LightModeOutlinedIcon fontSize="small" />
            ) : (
              <DarkModeOutlinedIcon fontSize="small" />
            )}
          </IconButton>
        </Tooltip>
        <Box sx={{ width: 1, height: 24, bgcolor: "divider", mx: 0.5 }} />
        <Avatar
          sx={{
            width: 34,
            height: 34,
            fontSize: 14,
            fontWeight: 700,
            background: `linear-gradient(135deg, ${persona.accent}, #6366F1)`,
          }}
        >
          {persona.label[0]}
        </Avatar>
      </Stack>
    </Stack>
  );
}
