"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import Box from "@mui/material/Box";
import Stack from "@mui/material/Stack";
import Typography from "@mui/material/Typography";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import IconButton from "@mui/material/IconButton";
import Chip from "@mui/material/Chip";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import ToggleButton from "@mui/material/ToggleButton";
import ToggleButtonGroup from "@mui/material/ToggleButtonGroup";
import Divider from "@mui/material/Divider";
import List from "@mui/material/List";
import ListItemButton from "@mui/material/ListItemButton";
import ListItemText from "@mui/material/ListItemText";
import AddCommentOutlinedIcon from "@mui/icons-material/AddCommentOutlined";
import SendOutlinedIcon from "@mui/icons-material/SendOutlined";
import GroupOutlinedIcon from "@mui/icons-material/GroupOutlined";
import FlagOutlinedIcon from "@mui/icons-material/FlagOutlined";
import PersonAddOutlinedIcon from "@mui/icons-material/PersonAddOutlined";
import LogoutOutlinedIcon from "@mui/icons-material/LogoutOutlined";
import GlassCard from "@/components/ui/GlassCard";
import UserAvatar from "@/components/ui/UserAvatar";
import { useAuth } from "@/lib/auth/AuthContext";
import { useToast } from "@/lib/toast/ToastContext";
import { clientApiOrigin } from "@/lib/api/clientOrigin";
import {
  addChatParticipant,
  listChatParticipants,
  listConversations,
  listMessages,
  markConversationRead,
  removeChatParticipant,
  reportMessage,
  searchMessages,
  sendMessage,
  startConversation,
} from "@/lib/api/chat";
import { ApiError } from "@/lib/api/http";
import type { ChatMessage, Conversation } from "@/lib/api/types";

function NewConversationDialog({
  onClose,
  onStarted,
}: {
  onClose: () => void;
  onStarted: (conversation: Conversation) => void;
}) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [mode, setMode] = useState<"direct" | "group">("direct");
  const [recipientUserId, setRecipientUserId] = useState("");
  const [groupName, setGroupName] = useState("");
  const [memberIds, setMemberIds] = useState("");

  const mutation = useMutation({
    mutationFn: () =>
      startConversation(clientApiOrigin(), accessToken as string, {
        recipient_user_id: mode === "direct" ? recipientUserId : undefined,
        participant_user_ids:
          mode === "group"
            ? memberIds
                .split(",")
                .map((id) => id.trim())
                .filter(Boolean)
            : undefined,
        name: mode === "group" ? groupName : undefined,
      }),
    onSuccess: (conversation) => {
      queryClient.invalidateQueries({ queryKey: ["conversations"] });
      onStarted(conversation);
      onClose();
    },
    onError: (error) => {
      showToast(
        error instanceof ApiError ? error.message : "Could not start this conversation.",
        "error",
      );
    },
  });

  const canSubmit =
    mode === "direct" ? recipientUserId.trim().length > 0 : groupName.trim().length > 0 && memberIds.trim().length > 0;

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>New message</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ mt: 1 }}>
          <ToggleButtonGroup
            value={mode}
            exclusive
            size="small"
            onChange={(_, value) => value && setMode(value)}
          >
            <ToggleButton value="direct">Direct</ToggleButton>
            <ToggleButton value="group">Group</ToggleButton>
          </ToggleButtonGroup>

          {mode === "direct" ? (
            <TextField
              label="Recipient's user id"
              size="small"
              fullWidth
              value={recipientUserId}
              onChange={(e) => setRecipientUserId(e.target.value)}
            />
          ) : (
            <>
              <TextField
                label="Group name"
                size="small"
                fullWidth
                value={groupName}
                onChange={(e) => setGroupName(e.target.value)}
              />
              <TextField
                label="Member user ids"
                size="small"
                fullWidth
                value={memberIds}
                onChange={(e) => setMemberIds(e.target.value)}
                helperText="Comma-separated — at least two other members."
              />
            </>
          )}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={!canSubmit || mutation.isPending} onClick={() => mutation.mutate()}>
          Start
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function ConversationList({
  conversations,
  selectedId,
  onSelect,
}: {
  conversations: Conversation[];
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  if (conversations.length === 0) {
    return (
      <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>
        No conversations yet.
      </Typography>
    );
  }
  return (
    <Stack>
      {conversations.map((c) => (
        <Box
          key={c.id}
          onClick={() => onSelect(c.id)}
          sx={{
            p: 1.5,
            cursor: "pointer",
            borderRadius: 1,
            bgcolor: c.id === selectedId ? "action.selected" : "transparent",
            "&:hover": { bgcolor: "action.hover" },
          }}
        >
          <Stack direction="row" justifyContent="space-between" alignItems="center">
            <Typography variant="body2" sx={{ fontWeight: c.unread_count > 0 ? 700 : 400 }}>
              {c.display_name}
            </Typography>
            {c.unread_count > 0 ? <Chip size="small" label={c.unread_count} color="primary" /> : null}
          </Stack>
          {c.last_message_body ? (
            <Typography variant="caption" color="text.secondary" noWrap sx={{ display: "block" }}>
              {c.last_message_body}
            </Typography>
          ) : null}
        </Box>
      ))}
    </Stack>
  );
}

function GroupMembersDialog({ conversation, onClose }: { conversation: Conversation; onClose: () => void }) {
  const { accessToken, me } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [userId, setUserId] = useState("");
  const isCreator = conversation.created_by === me?.id;

  const participantsQuery = useQuery({
    queryKey: ["conversation-participants", conversation.id, accessToken],
    queryFn: () => listChatParticipants(clientApiOrigin(), accessToken as string, conversation.id),
    enabled: !!accessToken,
  });

  function refresh() {
    queryClient.invalidateQueries({ queryKey: ["conversation-participants", conversation.id] });
  }

  const addMutation = useMutation({
    mutationFn: () =>
      addChatParticipant(clientApiOrigin(), accessToken as string, conversation.id, { user_id: userId.trim() }),
    onSuccess: () => {
      setUserId("");
      refresh();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not add this member.", "error");
    },
  });

  const removeMutation = useMutation({
    mutationFn: (id: string) => removeChatParticipant(clientApiOrigin(), accessToken as string, conversation.id, id),
    onSuccess: (_data, removedId) => {
      refresh();
      if (removedId === me?.id) onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not remove this member.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>{conversation.display_name} — members</DialogTitle>
      <DialogContent>
        <Stack spacing={1.5} sx={{ mt: 1 }}>
          {(participantsQuery.data ?? []).map((participant) => (
            <Stack key={participant.user_id} direction="row" justifyContent="space-between" alignItems="center">
              <Typography variant="body2">
                {participant.display_name}
                {participant.user_id === conversation.created_by ? " (creator)" : ""}
                {participant.user_id === me?.id ? " (you)" : ""}
              </Typography>
              {isCreator || participant.user_id === me?.id ? (
                <Button
                  size="small"
                  color="error"
                  startIcon={participant.user_id === me?.id ? <LogoutOutlinedIcon fontSize="small" /> : undefined}
                  disabled={removeMutation.isPending}
                  onClick={() => removeMutation.mutate(participant.user_id)}
                >
                  {participant.user_id === me?.id ? "Leave" : "Remove"}
                </Button>
              ) : null}
            </Stack>
          ))}
          {isCreator ? (
            <>
              <Divider />
              <Stack direction="row" spacing={1}>
                <TextField
                  size="small"
                  fullWidth
                  label="Add member — user id"
                  value={userId}
                  onChange={(e) => setUserId(e.target.value)}
                />
                <Button
                  variant="outlined"
                  startIcon={<PersonAddOutlinedIcon fontSize="small" />}
                  disabled={!userId.trim() || addMutation.isPending}
                  onClick={() => addMutation.mutate()}
                >
                  Add
                </Button>
              </Stack>
            </>
          ) : null}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}

function ReportMessageDialog({ message, onClose }: { message: ChatMessage; onClose: () => void }) {
  const { accessToken } = useAuth();
  const { showToast } = useToast();
  const [reason, setReason] = useState("");

  const mutation = useMutation({
    mutationFn: () => reportMessage(clientApiOrigin(), accessToken as string, message.id, { reason }),
    onSuccess: () => {
      showToast("Reported for review.", "success");
      onClose();
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not report this message.", "error");
    },
  });

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="xs">
      <DialogTitle>Report this message</DialogTitle>
      <DialogContent>
        <Stack spacing={1.5} sx={{ mt: 1 }}>
          <Typography variant="caption" color="text.secondary">
            From {message.sender_display_name}: &quot;{message.body}&quot;
          </Typography>
          <TextField
            size="small"
            fullWidth
            multiline
            minRows={2}
            label="Reason"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
          />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          color="error"
          disabled={!reason.trim() || mutation.isPending}
          onClick={() => mutation.mutate()}
        >
          Report
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function MessageThread({ conversation }: { conversation: Conversation }) {
  const { accessToken, me } = useAuth();
  const { showToast } = useToast();
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState("");
  const [managingMembers, setManagingMembers] = useState(false);
  const [reporting, setReporting] = useState<ChatMessage | null>(null);

  const messagesQuery = useQuery({
    queryKey: ["conversation-messages", conversation.id, accessToken],
    queryFn: () => listMessages(clientApiOrigin(), accessToken as string, conversation.id),
    enabled: !!accessToken,
    refetchInterval: 4000,
  });

  const sendMutation = useMutation({
    mutationFn: () => sendMessage(clientApiOrigin(), accessToken as string, conversation.id, { body: draft }),
    onSuccess: () => {
      setDraft("");
      queryClient.invalidateQueries({ queryKey: ["conversation-messages", conversation.id] });
      queryClient.invalidateQueries({ queryKey: ["conversations"] });
    },
    onError: (error) => {
      showToast(error instanceof ApiError ? error.message : "Could not send this message.", "error");
    },
  });

  return (
    <Stack sx={{ height: "100%" }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ p: 2, pb: 1 }}>
        <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
          {conversation.display_name}
        </Typography>
        {conversation.kind === "group" ? (
          <Button size="small" startIcon={<GroupOutlinedIcon fontSize="small" />} onClick={() => setManagingMembers(true)}>
            Members
          </Button>
        ) : null}
      </Stack>
      <Divider />
      <Box sx={{ flex: 1, overflowY: "auto", p: 2, minHeight: 320, maxHeight: 420 }}>
        <Stack spacing={1.5}>
          {(messagesQuery.data ?? []).map((m) => {
            const mine = m.sender_user_id === me?.id;
            return (
              <Stack
                key={m.id}
                direction="row"
                spacing={1}
                alignItems="flex-end"
                justifyContent={mine ? "flex-end" : "flex-start"}
              >
                {!mine ? (
                  <UserAvatar
                    userId={m.sender_user_id}
                    name={m.sender_display_name}
                    size={28}
                  />
                ) : null}
                <Stack alignItems={mine ? "flex-end" : "flex-start"} sx={{ maxWidth: "75%" }}>
                  <Box
                    sx={{
                      p: 1.25,
                      borderRadius: 2,
                      bgcolor: mine ? "primary.main" : "action.hover",
                      color: mine ? "primary.contrastText" : "text.primary",
                    }}
                  >
                    {!mine ? (
                      <Typography variant="caption" sx={{ fontWeight: 700, display: "block" }}>
                        {m.sender_display_name}
                      </Typography>
                    ) : null}
                    <Typography variant="body2">{m.body}</Typography>
                  </Box>
                  <Stack direction="row" spacing={1} alignItems="center">
                    <Typography variant="caption" color="text.secondary">
                      {new Date(m.created_at).toLocaleTimeString()}
                    </Typography>
                    {!mine ? (
                      <IconButton size="small" aria-label="Report message" onClick={() => setReporting(m)}>
                        <FlagOutlinedIcon sx={{ fontSize: 14 }} />
                      </IconButton>
                    ) : null}
                  </Stack>
                </Stack>
              </Stack>
            );
          })}
          {(messagesQuery.data ?? []).length === 0 ? (
            <Typography variant="body2" color="text.secondary">
              No messages yet — say hello.
            </Typography>
          ) : null}
        </Stack>
      </Box>
      <Divider />
      <Stack direction="row" spacing={1} sx={{ p: 1.5 }}>
        <TextField
          size="small"
          fullWidth
          placeholder="Write a message…"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && draft.trim()) {
              e.preventDefault();
              sendMutation.mutate();
            }
          }}
        />
        <IconButton
          color="primary"
          disabled={!draft.trim() || sendMutation.isPending}
          onClick={() => sendMutation.mutate()}
          aria-label="Send"
        >
          <SendOutlinedIcon />
        </IconButton>
      </Stack>

      {managingMembers ? (
        <GroupMembersDialog conversation={conversation} onClose={() => setManagingMembers(false)} />
      ) : null}
      {reporting ? <ReportMessageDialog message={reporting} onClose={() => setReporting(null)} /> : null}
    </Stack>
  );
}

export default function ChatPage() {
  const { accessToken } = useAuth();
  const queryClient = useQueryClient();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [composing, setComposing] = useState(false);
  const [searchText, setSearchText] = useState("");
  const trimmedSearch = searchText.trim();

  const conversationsQuery = useQuery({
    queryKey: ["conversations", accessToken],
    queryFn: () => listConversations(clientApiOrigin(), accessToken as string),
    enabled: !!accessToken,
    refetchInterval: 8000,
  });

  const searchQuery = useQuery({
    queryKey: ["chat-search", accessToken, trimmedSearch],
    queryFn: () =>
      searchMessages(clientApiOrigin(), accessToken as string, {
        q: trimmedSearch,
        limit: 30,
      }),
    enabled: !!accessToken && trimmedSearch.length > 0,
  });

  const markReadMutation = useMutation({
    mutationFn: (conversationId: string) =>
      markConversationRead(clientApiOrigin(), accessToken as string, conversationId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["conversations"] });
    },
  });

  function selectConversation(id: string) {
    setSelectedId(id);
    markReadMutation.mutate(id);
  }

  const conversations = conversationsQuery.data ?? [];
  const selected = conversations.find((c) => c.id === selectedId) ?? null;

  return (
    <Stack spacing={3} sx={{ height: "100%" }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Stack>
          <Typography variant="h5" sx={{ fontWeight: 700 }}>
            Messages
          </Typography>
          <Typography variant="body2" color="text.secondary">
            Direct and group conversations with others in your organization.
          </Typography>
        </Stack>
        <Button variant="contained" startIcon={<AddCommentOutlinedIcon />} onClick={() => setComposing(true)}>
          New message
        </Button>
      </Stack>

      <Stack direction="row" spacing={2} sx={{ flex: 1, minHeight: 420 }}>
        <GlassCard sx={{ width: 280, overflowY: "auto", p: 1 }}>
          <Box sx={{ p: 1 }}>
            <TextField
              size="small"
              fullWidth
              placeholder="Search messages…"
              aria-label="Search messages"
              value={searchText}
              onChange={(e) => setSearchText(e.target.value)}
            />
          </Box>
          {trimmedSearch ? (
            searchQuery.isPending ? (
              <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>
                Searching…
              </Typography>
            ) : searchQuery.error ? (
              <Typography variant="body2" color="error" sx={{ p: 2 }}>
                Could not search messages.
              </Typography>
            ) : (searchQuery.data ?? []).length === 0 ? (
              <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>
                No matching messages.
              </Typography>
            ) : (
              <List dense disablePadding>
                {(searchQuery.data ?? []).map((match) => (
                  <ListItemButton
                    key={match.id}
                    selected={match.conversation_id === selectedId}
                    onClick={() => selectConversation(match.conversation_id)}
                  >
                    <ListItemText
                      primary={match.sender_display_name}
                      secondary={match.body}
                      secondaryTypographyProps={{ noWrap: true }}
                    />
                  </ListItemButton>
                ))}
              </List>
            )
          ) : conversationsQuery.isPending ? (
            <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>
              Loading…
            </Typography>
          ) : conversationsQuery.error ? (
            <Typography variant="body2" color="error" sx={{ p: 2 }}>
              Could not load conversations.
            </Typography>
          ) : (
            <ConversationList conversations={conversations} selectedId={selectedId} onSelect={selectConversation} />
          )}
        </GlassCard>

        <GlassCard sx={{ flex: 1, p: 0 }}>
          {selected ? (
            <MessageThread conversation={selected} />
          ) : (
            <Stack alignItems="center" justifyContent="center" sx={{ height: "100%", p: 4 }}>
              <Typography variant="body2" color="text.secondary">
                Select a conversation, or start a new one.
              </Typography>
            </Stack>
          )}
        </GlassCard>
      </Stack>

      {composing ? (
        <NewConversationDialog onClose={() => setComposing(false)} onStarted={(c) => setSelectedId(c.id)} />
      ) : null}
    </Stack>
  );
}
