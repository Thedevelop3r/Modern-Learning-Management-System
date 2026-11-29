"use client";

import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import katex from "katex";
import "katex/dist/katex.min.css";
import Stack from "@mui/material/Stack";
import Box from "@mui/material/Box";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import ToggleButton from "@mui/material/ToggleButton";
import ToggleButtonGroup from "@mui/material/ToggleButtonGroup";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import DeleteOutlineOutlinedIcon from "@mui/icons-material/DeleteOutlineOutlined";
import GestureOutlinedIcon from "@mui/icons-material/GestureOutlined";
import CropSquareOutlinedIcon from "@mui/icons-material/CropSquareOutlined";
import PanoramaFishEyeOutlinedIcon from "@mui/icons-material/PanoramaFishEyeOutlined";
import HorizontalRuleOutlinedIcon from "@mui/icons-material/HorizontalRuleOutlined";
import TitleOutlinedIcon from "@mui/icons-material/TitleOutlined";
import FunctionsOutlinedIcon from "@mui/icons-material/FunctionsOutlined";
import CodeOutlinedIcon from "@mui/icons-material/CodeOutlined";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import { addStroke, clearWhiteboard, listStrokes } from "@/lib/api/liveCollab";
import { ApiError } from "@/lib/api/http";
import type { Stroke } from "@/lib/api/types";

const WIDTH = 900;
const HEIGHT = 500;
const DEFAULT_COLOR = "#6366F1";
const DEFAULT_WIDTH = 2.5;
const COLORS = ["#6366F1", "#F87171", "#34D399", "#FBBF24", "#F1F5F9"];
const CODE_LANGUAGES = ["python", "c", "cpp", "java", "javascript", "text"];

type Point = { x: number; y: number };
type Tool = "pen" | "rect" | "ellipse" | "line" | "text" | "math" | "code";

type PathObject = { kind: "path"; points: Point[]; color: string; width: number };
type ShapeObject = {
  kind: "shape";
  shape: "rect" | "ellipse" | "line";
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  color: string;
  width: number;
};
type TextObject = { kind: "text"; x: number; y: number; text: string; color: string; fontSize: number };
type MathObject = { kind: "math"; x: number; y: number; latex: string; color: string; fontSize: number };
type CodeObject = { kind: "code"; x: number; y: number; code: string; language: string; fontSize: number };
type CanvasObject = PathObject | ShapeObject | TextObject | MathObject | CodeObject;

/** Strokes saved by the pre-upgrade pen-only whiteboard have no `kind` at
 * all — read as a path, same as the pen tool here produces now. The
 * server stores this `data` opaquely either way (`live_whiteboard.rs`'s
 * own doc comment), so old and new objects coexist in the same session. */
function toCanvasObject(value: unknown): CanvasObject | null {
  if (!value || typeof value !== "object") return null;
  const v = value as Record<string, unknown>;
  if (!("kind" in v) && Array.isArray(v.points)) {
    return { kind: "path", points: v.points as Point[], color: (v.color as string) ?? DEFAULT_COLOR, width: (v.width as number) ?? DEFAULT_WIDTH };
  }
  if (v.kind === "path" && Array.isArray(v.points)) return v as PathObject;
  if (v.kind === "shape") return v as ShapeObject;
  if (v.kind === "text") return v as TextObject;
  if (v.kind === "math") return v as MathObject;
  if (v.kind === "code") return v as CodeObject;
  return null;
}

function drawPath(ctx: CanvasRenderingContext2D, object: PathObject) {
  if (object.points.length < 2) return;
  ctx.strokeStyle = object.color;
  ctx.lineWidth = object.width;
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(object.points[0].x, object.points[0].y);
  for (const point of object.points.slice(1)) ctx.lineTo(point.x, point.y);
  ctx.stroke();
}

function drawShape(ctx: CanvasRenderingContext2D, object: ShapeObject) {
  ctx.strokeStyle = object.color;
  ctx.lineWidth = object.width;
  ctx.beginPath();
  if (object.shape === "line") {
    ctx.moveTo(object.x1, object.y1);
    ctx.lineTo(object.x2, object.y2);
  } else if (object.shape === "rect") {
    ctx.rect(object.x1, object.y1, object.x2 - object.x1, object.y2 - object.y1);
  } else {
    const rx = Math.abs(object.x2 - object.x1) / 2;
    const ry = Math.abs(object.y2 - object.y1) / 2;
    ctx.ellipse((object.x1 + object.x2) / 2, (object.y1 + object.y2) / 2, rx, ry, 0, 0, 2 * Math.PI);
  }
  ctx.stroke();
}

/**
 * The shared "canvas" for a live session (teachable content — diagrams,
 * worked equations, annotated code, not just doodles): freehand pen and
 * basic shapes draw directly onto a `<canvas>`; text, math (KaTeX) and
 * code objects are positioned, scalable, selectable HTML overlaid on top
 * of it instead, since rasterising real typesetting into canvas pixels
 * isn't worth the dependency weight (html2canvas et al.) this would need.
 *
 * Still the same backend resource as the original pen-only whiteboard
 * (`live_whiteboard.rs`): a REST list polled every few seconds, not
 * pushed live — see that module's own doc comment for why. Every object
 * kind reuses the one opaque `data` field; the server has never
 * interpreted it and still doesn't.
 *
 * Known limitation: there's no per-object delete, because the backend
 * only exposes "add one" and "clear everything" (`clear_whiteboard`,
 * host/co-host only) — adding a per-object delete would mean a new
 * backend endpoint, out of scope for this pass.
 */
export default function Canvas({ sessionId, canClear }: { sessionId: string; canClear: boolean }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const drawingRef = useRef<Point[] | null>(null);
  const shapeStartRef = useRef<Point | null>(null);
  const [tool, setTool] = useState<Tool>("pen");
  const [color, setColor] = useState(DEFAULT_COLOR);
  const [strokeWidth, setStrokeWidth] = useState(DEFAULT_WIDTH);
  const [livePreview, setLivePreview] = useState<PathObject | ShapeObject | null>(null);
  const [pendingAt, setPendingAt] = useState<Point | null>(null);
  const [textDraft, setTextDraft] = useState("");
  const [codeLanguage, setCodeLanguage] = useState("python");

  const strokesQuery = useQuery({
    queryKey: ["live-whiteboard", sessionId, accessToken],
    queryFn: () => listStrokes(clientApiOrigin(), accessToken as string, sessionId),
    enabled: !!accessToken,
    refetchInterval: 4_000,
  });

  const objects: CanvasObject[] = (strokesQuery.data ?? [])
    .map((s: Stroke) => toCanvasObject(s.data))
    .filter((o): o is CanvasObject => o !== null);

  const addMutation = useMutation({
    mutationFn: (data: CanvasObject) => addStroke(clientApiOrigin(), accessToken as string, sessionId, { data }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["live-whiteboard", sessionId] }),
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not save that.", "error");
    },
  });

  const clearMutation = useMutation({
    mutationFn: () => clearWhiteboard(clientApiOrigin(), accessToken as string, sessionId),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["live-whiteboard", sessionId] }),
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not clear the canvas.", "error");
    },
  });

  function redraw(preview?: PathObject | ShapeObject | null) {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    for (const object of objects) {
      if (object.kind === "path") drawPath(ctx, object);
      else if (object.kind === "shape") drawShape(ctx, object);
    }
    if (preview?.kind === "path") drawPath(ctx, preview);
    else if (preview?.kind === "shape") drawShape(ctx, preview);
  }

  useEffect(() => {
    redraw();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [strokesQuery.data]);

  function pointFromEvent(event: React.PointerEvent<HTMLCanvasElement>): Point {
    const rect = event.currentTarget.getBoundingClientRect();
    return {
      x: ((event.clientX - rect.left) / rect.width) * WIDTH,
      y: ((event.clientY - rect.top) / rect.height) * HEIGHT,
    };
  }

  function onPointerDown(event: React.PointerEvent<HTMLCanvasElement>) {
    const point = pointFromEvent(event);
    if (tool === "pen") {
      drawingRef.current = [point];
    } else if (tool === "rect" || tool === "ellipse" || tool === "line") {
      shapeStartRef.current = point;
    } else {
      setPendingAt(point);
    }
  }

  function onPointerMove(event: React.PointerEvent<HTMLCanvasElement>) {
    const point = pointFromEvent(event);
    if (tool === "pen" && drawingRef.current) {
      drawingRef.current.push(point);
      setLivePreview({ kind: "path", points: drawingRef.current, color, width: strokeWidth });
      redraw({ kind: "path", points: drawingRef.current, color, width: strokeWidth });
    } else if (shapeStartRef.current) {
      const shape: ShapeObject = {
        kind: "shape",
        shape: tool as "rect" | "ellipse" | "line",
        x1: shapeStartRef.current.x,
        y1: shapeStartRef.current.y,
        x2: point.x,
        y2: point.y,
        color,
        width: strokeWidth,
      };
      setLivePreview(shape);
      redraw(shape);
    }
  }

  function onPointerUp() {
    if (tool === "pen") {
      const points = drawingRef.current;
      drawingRef.current = null;
      setLivePreview(null);
      if (points && points.length > 1) addMutation.mutate({ kind: "path", points, color, width: strokeWidth });
      else redraw();
    } else if (shapeStartRef.current) {
      const shape = livePreview as ShapeObject | null;
      shapeStartRef.current = null;
      setLivePreview(null);
      if (shape) addMutation.mutate(shape);
      else redraw();
    }
  }

  function closePending() {
    setPendingAt(null);
    setTextDraft("");
  }

  function submitPending() {
    if (!pendingAt || !textDraft.trim()) return closePending();
    if (tool === "text") {
      addMutation.mutate({ kind: "text", x: pendingAt.x, y: pendingAt.y, text: textDraft, color, fontSize: 20 });
    } else if (tool === "math") {
      addMutation.mutate({ kind: "math", x: pendingAt.x, y: pendingAt.y, latex: textDraft, color, fontSize: 22 });
    } else if (tool === "code") {
      addMutation.mutate({
        kind: "code",
        x: pendingAt.x,
        y: pendingAt.y,
        code: textDraft,
        language: codeLanguage,
        fontSize: 14,
      });
    }
    closePending();
  }

  return (
    <Stack spacing={1.5}>
      <Stack direction="row" justifyContent="space-between" alignItems="flex-start" flexWrap="wrap" gap={1}>
        <Stack direction="row" spacing={1} alignItems="center" flexWrap="wrap" gap={1}>
          <ToggleButtonGroup size="small" value={tool} exclusive onChange={(_, value) => value && setTool(value)}>
            <ToggleButton value="pen" title="Pen">
              <GestureOutlinedIcon fontSize="small" />
            </ToggleButton>
            <ToggleButton value="rect" title="Rectangle">
              <CropSquareOutlinedIcon fontSize="small" />
            </ToggleButton>
            <ToggleButton value="ellipse" title="Ellipse">
              <PanoramaFishEyeOutlinedIcon fontSize="small" />
            </ToggleButton>
            <ToggleButton value="line" title="Line">
              <HorizontalRuleOutlinedIcon fontSize="small" />
            </ToggleButton>
            <ToggleButton value="text" title="Text">
              <TitleOutlinedIcon fontSize="small" />
            </ToggleButton>
            <ToggleButton value="math" title="Math (LaTeX)">
              <FunctionsOutlinedIcon fontSize="small" />
            </ToggleButton>
            <ToggleButton value="code" title="Code">
              <CodeOutlinedIcon fontSize="small" />
            </ToggleButton>
          </ToggleButtonGroup>
          <Stack direction="row" spacing={0.5}>
            {COLORS.map((c) => (
              <Box
                key={c}
                onClick={() => setColor(c)}
                sx={{
                  width: 22,
                  height: 22,
                  borderRadius: "50%",
                  bgcolor: c,
                  cursor: "pointer",
                  outline: color === c ? "2px solid #fff" : "1px solid rgba(255,255,255,0.3)",
                  outlineOffset: 1,
                }}
              />
            ))}
          </Stack>
          <ToggleButtonGroup
            size="small"
            value={strokeWidth}
            exclusive
            onChange={(_, value) => value && setStrokeWidth(value)}
          >
            <ToggleButton value={1.5}>Thin</ToggleButton>
            <ToggleButton value={4}>Thick</ToggleButton>
          </ToggleButtonGroup>
        </Stack>
        {canClear ? (
          <Button
            size="small"
            color="error"
            startIcon={<DeleteOutlineOutlinedIcon fontSize="small" />}
            disabled={clearMutation.isPending}
            onClick={() => clearMutation.mutate()}
          >
            Clear
          </Button>
        ) : null}
      </Stack>

      <Typography variant="caption" color="text.secondary">
        {tool === "pen" || tool === "rect" || tool === "ellipse" || tool === "line"
          ? "Drag to draw."
          : "Click where you want to place it."}{" "}
        Everyone viewing this session sees it too (refreshes every few seconds).
      </Typography>

      <Box sx={{ position: "relative" }}>
        <canvas
          ref={canvasRef}
          width={WIDTH}
          height={HEIGHT}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerLeave={onPointerUp}
          style={{
            width: "100%",
            height: "auto",
            aspectRatio: `${WIDTH} / ${HEIGHT}`,
            display: "block",
            borderRadius: 8,
            border: "1px solid rgba(255,255,255,0.12)",
            background: "#0b0d14",
            touchAction: "none",
            cursor: tool === "pen" ? "crosshair" : tool === "rect" || tool === "ellipse" || tool === "line" ? "crosshair" : "text",
          }}
        />
        <Box sx={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {objects.map((object, index) => {
            if (object.kind === "text") {
              return (
                <Box
                  key={index}
                  sx={{
                    position: "absolute",
                    left: `${(object.x / WIDTH) * 100}%`,
                    top: `${(object.y / HEIGHT) * 100}%`,
                    color: object.color,
                    fontSize: object.fontSize,
                    fontWeight: 600,
                    whiteSpace: "pre-wrap",
                  }}
                >
                  {object.text}
                </Box>
              );
            }
            if (object.kind === "math") {
              return (
                <Box
                  key={index}
                  sx={{
                    position: "absolute",
                    left: `${(object.x / WIDTH) * 100}%`,
                    top: `${(object.y / HEIGHT) * 100}%`,
                    color: object.color,
                    fontSize: object.fontSize,
                    bgcolor: "rgba(11,13,20,0.6)",
                    borderRadius: 1,
                    px: 0.5,
                  }}
                  dangerouslySetInnerHTML={{
                    __html: katex.renderToString(object.latex, { throwOnError: false, displayMode: false }),
                  }}
                />
              );
            }
            if (object.kind === "code") {
              return (
                <Box
                  key={index}
                  component="pre"
                  sx={{
                    position: "absolute",
                    left: `${(object.x / WIDTH) * 100}%`,
                    top: `${(object.y / HEIGHT) * 100}%`,
                    m: 0,
                    p: 1,
                    fontSize: object.fontSize,
                    fontFamily: "ui-monospace, monospace",
                    color: "#E2E8F0",
                    bgcolor: "rgba(17,19,28,0.92)",
                    border: "1px solid rgba(255,255,255,0.12)",
                    borderRadius: 1,
                    maxWidth: "70%",
                    whiteSpace: "pre-wrap",
                  }}
                >
                  {object.code}
                </Box>
              );
            }
            return null;
          })}
        </Box>
      </Box>

      <Dialog open={!!pendingAt} onClose={closePending} fullWidth maxWidth="xs">
        <DialogTitle>
          {tool === "text" ? "Add text" : tool === "math" ? "Add a math expression (LaTeX)" : "Add a code snippet"}
        </DialogTitle>
        <DialogContent>
          <Stack spacing={1.5} sx={{ mt: 1 }}>
            {tool === "code" ? (
              <TextField
                select
                size="small"
                label="Language"
                value={codeLanguage}
                onChange={(e) => setCodeLanguage(e.target.value)}
              >
                {CODE_LANGUAGES.map((lang) => (
                  <MenuItem key={lang} value={lang}>
                    {lang}
                  </MenuItem>
                ))}
              </TextField>
            ) : null}
            <TextField
              autoFocus
              size="small"
              fullWidth
              multiline={tool !== "text"}
              minRows={tool === "code" ? 4 : tool === "math" ? 2 : 1}
              label={tool === "math" ? "LaTeX, e.g. x = \\frac{-b \\pm \\sqrt{b^2-4ac}}{2a}" : "Content"}
              value={textDraft}
              onChange={(e) => setTextDraft(e.target.value)}
            />
            {tool === "math" && textDraft.trim() ? (
              <Box
                sx={{ p: 1, bgcolor: "action.hover", borderRadius: 1 }}
                dangerouslySetInnerHTML={{
                  __html: katex.renderToString(textDraft, { throwOnError: false }),
                }}
              />
            ) : null}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={closePending}>Cancel</Button>
          <Button variant="contained" disabled={!textDraft.trim()} onClick={submitPending}>
            Add
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}
