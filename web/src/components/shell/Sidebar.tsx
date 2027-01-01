"use client";

import { keyframes } from "@emotion/react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import Box from "@mui/material/Box";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import { alpha } from "@mui/material/styles";
import type { Persona } from "@/lib/personas";

const activeIn = keyframes`
  from {
    opacity: 0;
    transform: scale(0.96);
  }
  to {
    opacity: 1;
    transform: none;
  }
`;

export default function Sidebar({ persona }: { persona: Persona }) {
  const pathname = usePathname();
  const Icon = persona.icon;

  return (
    <Box
      component="nav"
      aria-label={`${persona.label} navigation`}
      sx={(theme) => ({
        width: 260,
        flexShrink: 0,
        height: "100%",
        p: 2,
        display: { xs: "none", md: "flex" },
        flexDirection: "column",
        borderInlineEnd: "1px solid",
        borderColor: theme.palette.divider,
        background: theme.palette.mode === "dark" ? "rgba(10,11,16,0.4)" : "rgba(255,255,255,0.5)",
        backdropFilter: "blur(16px)",
      })}
    >
      <Stack direction="row" alignItems="center" spacing={1.5} sx={{ px: 1, py: 1.5, mb: 2 }}>
        <Box
          aria-hidden="true"
          sx={{
            width: 34,
            height: 34,
            borderRadius: "10px",
            display: "grid",
            placeItems: "center",
            background: "linear-gradient(135deg, #6366F1, #22D3EE)",
            boxShadow: "0 8px 20px -6px rgba(99,102,241,0.6)",
          }}
        >
          <Typography sx={{ fontWeight: 800, fontSize: 15, color: "#fff" }}>M</Typography>
        </Box>
        <Stack sx={{ minWidth: 0 }}>
          <Typography variant="subtitle2" sx={{ fontWeight: 700, lineHeight: 1.1 }}>
            Modern LMS
          </Typography>
          <Typography variant="caption" color="text.secondary" noWrap>
            {persona.description}
          </Typography>
        </Stack>
      </Stack>

      <Stack spacing={0.5} sx={{ flexGrow: 1 }}>
        {persona.nav.map((item) => {
          const active = pathname === item.href;
          const ItemIcon = item.icon;
          return (
            <Box key={item.href} sx={{ position: "relative" }}>
              {active && (
                <Box
                  aria-hidden="true"
                  sx={{
                    position: "absolute",
                    inset: 0,
                    borderRadius: "10px",
                    background: alpha(persona.accent, 0.14),
                    border: `1px solid ${alpha(persona.accent, 0.3)}`,
                    animation: `${activeIn} 180ms ease-out`,
                    "@media (prefers-reduced-motion: reduce)": { animation: "none" },
                  }}
                />
              )}
              <Link
                href={item.href}
                aria-current={active ? "page" : undefined}
                style={{ textDecoration: "none", display: "block", position: "relative", zIndex: 1 }}
              >
                <Stack
                  direction="row"
                  alignItems="center"
                  spacing={1.5}
                  sx={{
                    px: 1.5,
                    py: 1.1,
                    borderRadius: 2.5,
                    color: active ? "text.primary" : "text.secondary",
                    transition: "color 150ms ease",
                    "&:hover": { color: "text.primary" },
                  }}
                >
                  <ItemIcon
                    aria-hidden="true"
                    sx={{ fontSize: 20, color: active ? persona.accent : "inherit" }}
                  />
                  <Typography variant="body2" sx={{ fontWeight: active ? 600 : 500 }}>
                    {item.label}
                  </Typography>
                </Stack>
              </Link>
            </Box>
          );
        })}
      </Stack>

      <Stack spacing={1} sx={{ pt: 2, borderTop: "1px solid", borderColor: "divider" }}>
        <Link href="/" style={{ textDecoration: "none" }}>
          <Stack direction="row" alignItems="center" spacing={1.5} sx={{ px: 1.5, py: 1, color: "text.secondary" }}>
            <Icon sx={{ fontSize: 18 }} />
            <Typography variant="caption">Switch persona</Typography>
          </Stack>
        </Link>
      </Stack>
    </Box>
  );
}
