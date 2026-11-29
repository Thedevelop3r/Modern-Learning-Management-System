"use client";

import { useEffect, useState } from "react";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Alert from "@mui/material/Alert";
import Badge from "@mui/material/Badge";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Chip from "@mui/material/Chip";
import CircularProgress from "@mui/material/CircularProgress";
import Divider from "@mui/material/Divider";
import IconButton from "@mui/material/IconButton";
import InputAdornment from "@mui/material/InputAdornment";
import List from "@mui/material/List";
import ListItemButton from "@mui/material/ListItemButton";
import Stack from "@mui/material/Stack";
import TextField from "@mui/material/TextField";
import Tooltip from "@mui/material/Tooltip";
import Typography from "@mui/material/Typography";
import useMediaQuery from "@mui/material/useMediaQuery";
import { useTheme } from "@mui/material/styles";
import ArrowBackIcon from "@mui/icons-material/ArrowBack";
import CreateOutlinedIcon from "@mui/icons-material/CreateOutlined";
import DeleteForeverOutlinedIcon from "@mui/icons-material/DeleteForeverOutlined";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import ForwardOutlinedIcon from "@mui/icons-material/ForwardOutlined";
import MarkEmailUnreadOutlinedIcon from "@mui/icons-material/MarkEmailUnreadOutlined";
import RefreshIcon from "@mui/icons-material/Refresh";
import ReplyAllOutlinedIcon from "@mui/icons-material/ReplyAllOutlined";
import ReplyOutlinedIcon from "@mui/icons-material/ReplyOutlined";
import RestoreFromTrashOutlinedIcon from "@mui/icons-material/RestoreFromTrashOutlined";
import SearchIcon from "@mui/icons-material/Search";
import StarIcon from "@mui/icons-material/Star";
import StarBorderIcon from "@mui/icons-material/StarBorder";
import GlassCard from "@/components/ui/GlassCard";
import { ApiError } from "@/lib/api/http";
import { useToast } from "@/lib/toast/ToastContext";
import ComposeDialog, { type ComposeInitial } from "./ComposeDialog";
import {
  prefixedSubject,
  quoted,
  replyAllCc,
  replyAllRecipients,
  type MailAdapter,
  type MailFolderKey,
  type MailMessage,
  type MailSummary,
} from "./types";

const PAGE_SIZE = 50;

type MailClientProps = {
  adapter: MailAdapter;
  /** Unread messages in the inbox, for the folder badge. */
  unread?: number;
  /** Called after anything that can change the unread count. */
  onChanged?: () => void;
};

/**
 * A complete mailbox: folders, search, an unread filter, a message list
 * with paging, a reader, and compose / reply / reply-all / forward, mark
 * unread, star, trash, restore, delete forever and empty trash. Bodies are
 * plain text rendered as text, never as HTML.
 */
export default function MailClient({ adapter, unread, onChanged }: MailClientProps) {
  const theme = useTheme();
  const narrow = useMediaQuery(theme.breakpoints.down("md"));
  const queryClient = useQueryClient();
  const { showToast } = useToast();
  const [folder, setFolder] = useState<MailFolderKey>("inbox");
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  const [unreadOnly, setUnreadOnly] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [compose, setCompose] = useState<ComposeInitial | null>(null);

  // Search once typing pauses.
  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(search.trim()), 300);
    return () => window.clearTimeout(timer);
  }, [search]);

  const listKey = ["mail", adapter.address, folder, query, unreadOnly];
  const messages = useInfiniteQuery({
    queryKey: listKey,
    queryFn: ({ pageParam }) =>
      adapter.list({ folder, q: query || undefined, unread: unreadOnly || undefined, before: pageParam }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => (last.length >= PAGE_SIZE ? last[last.length - 1].id : undefined),
  });
  const items = messages.data?.pages.flat() ?? [];

  const opened = useQuery({
    queryKey: ["mail-message", adapter.address, selectedId],
    queryFn: () => adapter.read(selectedId as string),
    enabled: selectedId !== null,
  });

  // Opening an unread message marks it read on the server; refresh the list and badge.
  const openedId = opened.data?.id;
  useEffect(() => {
    if (!openedId) return;
    void queryClient.invalidateQueries({ queryKey: ["mail", adapter.address] });
    onChanged?.();
  }, [openedId, adapter.address, queryClient, onChanged]);

  function refresh() {
    void queryClient.invalidateQueries({ queryKey: ["mail", adapter.address] });
    onChanged?.();
  }

  function fail(err: unknown) {
    showToast(err instanceof ApiError ? err.message : "Something went wrong. Try again.", "error");
  }

  const update = useMutation({
    mutationFn: ({ id, patch }: { id: string; patch: Parameters<MailAdapter["update"]>[1] }) =>
      adapter.update(id, patch),
    onSuccess: (message, { patch }) => {
      queryClient.setQueryData(["mail-message", adapter.address, message.id], message);
      if (patch.folder) setSelectedId(null);
      if (patch.read === false) setSelectedId(null);
      refresh();
    },
    onError: fail,
  });

  const remove = useMutation({
    mutationFn: (id: string) => adapter.remove(id),
    onSuccess: () => {
      setSelectedId(null);
      showToast("Deleted for good", "success");
      refresh();
    },
    onError: fail,
  });

  const emptyTrash = useMutation({
    mutationFn: () => adapter.emptyTrash(),
    onSuccess: (count) => {
      setSelectedId(null);
      showToast(count === 1 ? "1 message deleted" : `${count} messages deleted`, "success");
      refresh();
    },
    onError: fail,
  });

  function chooseFolder(key: MailFolderKey) {
    setFolder(key);
    setSelectedId(null);
    setUnreadOnly(false);
  }

  function reply(message: MailMessage, all: boolean) {
    const when = new Date(message.created_at).toLocaleString();
    const sender = message.from_name ? `${message.from_name} <${message.from_address}>` : message.from_address;
    setCompose({
      title: all ? "Reply all" : "Reply",
      to: all ? replyAllRecipients(message, adapter.address) : [message.from_address],
      cc: all ? replyAllCc(message, adapter.address) : [],
      subject: prefixedSubject("Re", message.subject),
      body: quoted(message, `On ${when}, ${sender} wrote:`),
      in_reply_to: message.id,
    });
  }

  /** A draft opens in the composer rather than the reader. */
  async function openDraft(id: string) {
    try {
      const draft = await adapter.read(id);
      setCompose({
        title: "Draft",
        to: draft.to_addresses,
        cc: draft.cc_addresses ?? [],
        subject: draft.subject,
        body: draft.body,
        in_reply_to: draft.in_reply_to,
        draft_id: draft.id,
      });
    } catch (err) {
      fail(err);
    }
  }

  function forward(message: MailMessage) {
    const header = [
      "---------- Forwarded message ----------",
      `From: ${message.from_name ? `${message.from_name} <${message.from_address}>` : message.from_address}`,
      `Date: ${new Date(message.created_at).toLocaleString()}`,
      `Subject: ${message.subject}`,
      `To: ${message.to_addresses.join(", ")}`,
    ].join("\n");
    setCompose({
      title: "Forward",
      to: [],
      subject: prefixedSubject("Fwd", message.subject),
      body: `\n\n${header}\n\n${message.body}`,
    });
  }

  const folderRail = (
    <Stack
      direction={narrow ? "row" : "column"}
      spacing={narrow ? 1 : 0.5}
      sx={{ overflowX: narrow ? "auto" : "visible", pb: narrow ? 1 : 0 }}
    >
      <Button
        variant="contained"
        startIcon={<CreateOutlinedIcon />}
        onClick={() => setCompose({ title: "New message", to: [], subject: "", body: "" })}
        sx={{ mb: narrow ? 0 : 1.5, flexShrink: 0 }}
      >
        Compose
      </Button>
      {adapter.folders.map((f) => (
        <Button
          key={f.key}
          onClick={() => chooseFolder(f.key)}
          variant={folder === f.key ? "outlined" : "text"}
          color={folder === f.key ? "primary" : "inherit"}
          sx={{ justifyContent: "space-between", flexShrink: 0, gap: 2 }}
        >
          {f.label}
          {f.key === "inbox" && unread ? <Badge badgeContent={unread} color="primary" sx={{ mr: 1 }} /> : null}
        </Button>
      ))}
    </Stack>
  );

  const listPane = (
    <Stack sx={{ minWidth: 0, flex: 1 }}>
      <Stack direction="row" spacing={1} alignItems="center" sx={{ p: 1.5 }}>
        <TextField
          size="small"
          placeholder="Search mail"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          fullWidth
          slotProps={{
            input: {
              startAdornment: (
                <InputAdornment position="start">
                  <SearchIcon fontSize="small" />
                </InputAdornment>
              ),
            },
          }}
        />
        {folder === "inbox" ? (
          <Chip
            label="Unread"
            color={unreadOnly ? "primary" : "default"}
            variant={unreadOnly ? "filled" : "outlined"}
            onClick={() => setUnreadOnly((v) => !v)}
          />
        ) : null}
        <Tooltip title="Refresh">
          <IconButton onClick={refresh} aria-label="Refresh">
            <RefreshIcon />
          </IconButton>
        </Tooltip>
      </Stack>
      {folder === "trash" && items.length > 0 ? (
        <Box sx={{ px: 1.5, pb: 1 }}>
          <Button
            size="small"
            color="error"
            startIcon={<DeleteForeverOutlinedIcon />}
            disabled={emptyTrash.isPending}
            onClick={() => {
              if (window.confirm("Delete everything in the trash for good?")) emptyTrash.mutate();
            }}
          >
            Empty trash
          </Button>
        </Box>
      ) : null}
      <Divider />
      {messages.isLoading ? (
        <Box sx={{ p: 4, textAlign: "center" }}>
          <CircularProgress size={28} />
        </Box>
      ) : messages.isError ? (
        <Alert severity="error" sx={{ m: 2 }}>
          {messages.error instanceof ApiError ? messages.error.message : "Couldn't load messages."}
        </Alert>
      ) : items.length === 0 ? (
        <Typography color="text.secondary" sx={{ p: 4, textAlign: "center" }}>
          {query || unreadOnly ? "No matching messages." : `Nothing in ${folder}.`}
        </Typography>
      ) : (
        <List disablePadding sx={{ overflowY: "auto" }}>
          {items.map((item) => (
            <MessageRow
              key={item.id}
              item={item}
              folder={folder}
              selected={item.id === selectedId}
              onOpen={() => (folder === "drafts" ? void openDraft(item.id) : setSelectedId(item.id))}
            />
          ))}
          {messages.hasNextPage ? (
            <Box sx={{ p: 1.5, textAlign: "center" }}>
              <Button onClick={() => void messages.fetchNextPage()} disabled={messages.isFetchingNextPage}>
                {messages.isFetchingNextPage ? "Loading…" : "Load older"}
              </Button>
            </Box>
          ) : null}
        </List>
      )}
    </Stack>
  );

  const message = opened.data && opened.data.id === selectedId ? opened.data : null;
  const readerPane = (
    <Box sx={{ minWidth: 0, flex: 1.4, p: { xs: 2, md: 3 }, overflowY: "auto" }}>
      {selectedId === null ? (
        <Typography color="text.secondary" sx={{ textAlign: "center", mt: 8 }}>
          Choose a message to read it.
        </Typography>
      ) : opened.isLoading || !message ? (
        opened.isError ? (
          <Alert severity="error">Couldn&apos;t open this message.</Alert>
        ) : (
          <Box sx={{ textAlign: "center", mt: 6 }}>
            <CircularProgress size={28} />
          </Box>
        )
      ) : (
        <Stack spacing={2}>
          <Stack direction="row" alignItems="flex-start" spacing={1}>
            {narrow ? (
              <IconButton onClick={() => setSelectedId(null)} aria-label="Back to the list" sx={{ ml: -1 }}>
                <ArrowBackIcon />
              </IconButton>
            ) : null}
            <Typography variant="h6" sx={{ fontWeight: 700, flex: 1, overflowWrap: "anywhere" }}>
              {message.subject}
            </Typography>
            {adapter.supportsStar ? (
              <IconButton
                aria-label={message.starred ? "Unstar" : "Star"}
                onClick={() => update.mutate({ id: message.id, patch: { starred: !message.starred } })}
              >
                {message.starred ? <StarIcon color="warning" /> : <StarBorderIcon />}
              </IconButton>
            ) : null}
          </Stack>
          <Box>
            <Typography variant="body2" sx={{ overflowWrap: "anywhere" }}>
              <strong>{message.from_name ?? message.from_address}</strong>
              {message.from_name ? (
                <Typography component="span" variant="body2" color="text.secondary">
                  {" "}
                  &lt;{message.from_address}&gt;
                </Typography>
              ) : null}
            </Typography>
            <Typography variant="body2" color="text.secondary" sx={{ overflowWrap: "anywhere" }}>
              To {message.to_addresses.join(", ")}
              {message.cc_addresses && message.cc_addresses.length > 0 ? ` · Cc ${message.cc_addresses.join(", ")}` : ""} ·{" "}
              {new Date(message.created_at).toLocaleString()}
            </Typography>
          </Box>
          <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
            {message.folder === "trash" ? (
              <>
                <Button
                  size="small"
                  startIcon={<RestoreFromTrashOutlinedIcon />}
                  onClick={() => update.mutate({ id: message.id, patch: { folder: "inbox" } })}
                >
                  Restore
                </Button>
                <Button
                  size="small"
                  color="error"
                  startIcon={<DeleteForeverOutlinedIcon />}
                  onClick={() => {
                    if (window.confirm("Delete this message for good?")) remove.mutate(message.id);
                  }}
                >
                  Delete forever
                </Button>
              </>
            ) : (
              <>
                <Button size="small" startIcon={<ReplyOutlinedIcon />} onClick={() => reply(message, false)}>
                  Reply
                </Button>
                <Button size="small" startIcon={<ReplyAllOutlinedIcon />} onClick={() => reply(message, true)}>
                  Reply all
                </Button>
                <Button size="small" startIcon={<ForwardOutlinedIcon />} onClick={() => forward(message)}>
                  Forward
                </Button>
                {message.folder === "inbox" ? (
                  <Button
                    size="small"
                    startIcon={<MarkEmailUnreadOutlinedIcon />}
                    onClick={() => update.mutate({ id: message.id, patch: { read: false } })}
                  >
                    Mark unread
                  </Button>
                ) : null}
                <Button
                  size="small"
                  startIcon={<DeleteOutlineIcon />}
                  onClick={() => update.mutate({ id: message.id, patch: { folder: "trash" } })}
                >
                  Trash
                </Button>
              </>
            )}
          </Stack>
          <Divider />
          <Typography
            component="div"
            variant="body1"
            sx={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", lineHeight: 1.7 }}
          >
            {message.body}
          </Typography>
        </Stack>
      )}
    </Box>
  );

  return (
    <>
      <Stack direction={{ xs: "column", md: "row" }} spacing={2} sx={{ minHeight: { md: 560 } }}>
        <Box sx={{ width: { md: 200 }, flexShrink: 0 }}>{folderRail}</Box>
        <GlassCard sx={{ flex: 1, minWidth: 0, display: "flex", overflow: "hidden", p: 0 }}>
          {narrow ? (
            selectedId === null ? listPane : readerPane
          ) : (
            <>
              <Box sx={{ width: "42%", minWidth: 280, display: "flex", borderRight: 1, borderColor: "divider" }}>
                {listPane}
              </Box>
              {readerPane}
            </>
          )}
        </GlassCard>
      </Stack>

      {compose ? (
        <ComposeDialog
          initial={compose}
          onClose={() => setCompose(null)}
          onSend={(draft) => adapter.send(draft)}
          onSaveDraft={adapter.saveDraft}
          onSaved={() => {
            showToast("Draft saved", "success");
            refresh();
          }}
          showCc={adapter.supportsCc}
          onSent={(result) => {
            setCompose(null);
            const failed = result.deliveries.filter((d) => !d.delivered);
            if (failed.length === 0) {
              showToast("Sent", "success");
            } else {
              showToast(
                `Sent, but not delivered to ${failed.map((d) => d.to).join(", ")}: ${failed[0].error ?? "unknown error"}`,
                "warning",
              );
            }
            refresh();
          }}
        />
      ) : null}
    </>
  );
}

function MessageRow({
  item,
  folder,
  selected,
  onOpen,
}: {
  item: MailSummary;
  folder: MailFolderKey;
  selected: boolean;
  onOpen: () => void;
}) {
  const who =
    folder === "sent" || folder === "drafts"
      ? `To: ${item.to_addresses.join(", ") || "(nobody yet)"}`
      : (item.from_name ?? item.from_address);
  return (
    <ListItemButton selected={selected} onClick={onOpen} divider sx={{ alignItems: "flex-start", py: 1.25 }}>
      <Stack sx={{ minWidth: 0, flex: 1 }} spacing={0.25}>
        <Stack direction="row" spacing={1} alignItems="baseline">
          <Typography
            variant="body2"
            noWrap
            sx={{ flex: 1, fontWeight: item.read ? 400 : 700 }}
          >
            {who}
          </Typography>
          <Typography variant="caption" color="text.secondary" sx={{ flexShrink: 0 }}>
            {shortDate(item.created_at)}
          </Typography>
        </Stack>
        <Typography variant="body2" noWrap sx={{ fontWeight: item.read ? 400 : 700 }}>
          {item.starred ? "★ " : ""}
          {item.subject || "(no subject)"}
        </Typography>
        <Typography variant="caption" color="text.secondary" noWrap>
          {item.snippet}
        </Typography>
      </Stack>
    </ListItemButton>
  );
}

/** Time for today's messages, otherwise the date. */
function shortDate(iso: string): string {
  const date = new Date(iso);
  const now = new Date();
  return date.toDateString() === now.toDateString()
    ? date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })
    : date.toLocaleDateString([], { month: "short", day: "numeric" });
}
