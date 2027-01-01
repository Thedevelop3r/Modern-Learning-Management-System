"use client";

import Avatar from "@mui/material/Avatar";
import type { SxProps, Theme } from "@mui/material/styles";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { userAvatarUrl } from "@/lib/api/avatar";

function initialsFor(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return `${parts[0][0]}${parts[parts.length - 1][0]}`.toUpperCase();
}

export default function UserAvatar({
  userId,
  name,
  size = 32,
  version,
  sx,
}: {
  userId?: string | null;
  name: string;
  size?: number;
  version?: number;
  sx?: SxProps<Theme>;
}) {
  const src = userId ? userAvatarUrl(clientApiOrigin(), userId, version) : undefined;
  return (
    <Avatar
      src={src}
      alt={name}
      sx={{
        width: size,
        height: size,
        fontSize: Math.max(11, Math.round(size * 0.4)),
        fontWeight: 700,
        ...sx,
      }}
    >
      {initialsFor(name)}
    </Avatar>
  );
}
