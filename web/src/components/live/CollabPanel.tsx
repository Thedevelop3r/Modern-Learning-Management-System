"use client";

import { useState } from "react";
import Stack from "@mui/material/Stack";
import Tabs from "@mui/material/Tabs";
import Tab from "@mui/material/Tab";
import Canvas from "@/components/live/Canvas";
import PollsPanel from "@/components/live/PollsPanel";
import BreakoutRoomsPanel from "@/components/live/BreakoutRoomsPanel";

/** Canvas + polls + breakout rooms, shared between the host's
 * pre-meeting management dialog and the live meeting room's side panel. */
export default function CollabPanel({ sessionId, isHost }: { sessionId: string; isHost: boolean }) {
  const [tab, setTab] = useState(0);
  return (
    <Stack spacing={2}>
      <Tabs value={tab} onChange={(_, value) => setTab(value)}>
        <Tab label="Canvas" />
        <Tab label="Polls" />
        <Tab label="Breakout rooms" />
      </Tabs>
      {tab === 0 ? <Canvas sessionId={sessionId} canClear={isHost} /> : null}
      {tab === 1 ? <PollsPanel sessionId={sessionId} isHost={isHost} /> : null}
      {tab === 2 ? <BreakoutRoomsPanel sessionId={sessionId} isHost={isHost} /> : null}
    </Stack>
  );
}
