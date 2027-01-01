"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import type { JoinRoomResponse } from "@/lib/api/types";
import type {
  ClientMessage,
  MidMapping,
  ParticipantInfo,
  ServerMessage,
  SfuRole,
  TrackInfo,
  VideoLayer,
} from "./protocol";

export type SfuStatus = "connecting" | "connected" | "closed" | "error";

export type NetworkQuality = "good" | "fair" | "poor" | "unknown";

/** Classifies connection quality from packet loss ratio (0..1) and RTT in ms. */
export function classifyNetworkQuality(packetLossRatio: number, rttMs: number): NetworkQuality {
  if (packetLossRatio >= 0.05 || rttMs >= 300) return "poor";
  if (packetLossRatio >= 0.02 || rttMs >= 150) return "fair";
  return "good";
}

function isScreenShare(kind: TrackInfo["kind"]): boolean {
  return kind === "screen_share";
}

export type SfuSession = {
  status: SfuStatus;
  errorMessage: string | null;
  myParticipantId: number | null;
  myRole: SfuRole | null;
  participants: ParticipantInfo[];
  activeSpeakers: Set<number>;
  raisedHands: Set<number>;
  pausedVideoTrackIds: Set<string>;
  localStream: MediaStream | null;
  localScreenStream: MediaStream | null;
  remoteCameraStreams: Map<number, MediaStream>;
  remoteScreenStreams: Map<number, MediaStream>;
  localNetworkQuality: NetworkQuality;
  participantQuality: Map<number, NetworkQuality>;
  micEnabled: boolean;
  camEnabled: boolean;
  screenSharing: boolean;
  toggleMic: () => void;
  toggleCam: () => void;
  startScreenShare: () => Promise<void>;
  stopScreenShare: () => void;
  setVideoLayer: (layer: VideoLayer) => void;
  raiseHand: (raised: boolean) => void;
  setParticipantRole: (participantId: number, role: SfuRole) => void;
  muteParticipant: (participantId: number, kind: "audio" | "video", muted: boolean) => void;
  removeParticipant: (participantId: number) => void;
  leave: () => void;
};

const SIMULCAST_ENCODINGS: RTCRtpEncodingParameters[] = [
  { rid: "l", scaleResolutionDownBy: 4, maxBitrate: 150_000 },
  { rid: "m", scaleResolutionDownBy: 2, maxBitrate: 500_000 },
  { rid: "h", maxBitrate: 1_500_000 },
];

/**
 * Camera and microphone, falling back to whichever one works: asking for
 * both fails outright when either is missing, denied or busy. Null when
 * neither is available.
 */
export async function openLocalMedia(
  getUserMedia: (c: MediaStreamConstraints) => Promise<MediaStream> = (c) =>
    navigator.mediaDevices.getUserMedia(c),
): Promise<MediaStream | null> {
  const video = { width: 1280, height: 720 };
  for (const constraints of [{ audio: true, video }, { audio: true }, { video }]) {
    try {
      return await getUserMedia(constraints);
    } catch {
      // Try the next combination.
    }
  }
  return null;
}

/**
 * Joins one live session's media room and keeps a WebRTC session open
 * against the backend's real signalling protocol (`./protocol.ts`,
 * mirroring `backend/crates/live/src/protocol.rs`) for as long as the
 * caller passes the same `joinInfo` object (in practice: for the whole
 * lifetime of one `MeetingRoom` — a session is joined once, and leaving
 * unmounts the page rather than rejoining with a new `joinInfo`).
 *
 * Modelled directly on `media-sfu/static/dev.html` — the one browser
 * client proven against this exact protocol — generalised for a role
 * that can change mid-session (promote/demote) and for screen share (a
 * second video transceiver on the same publisher transport, tagged via
 * `screen_mid`).
 *
 * Remote media is mutated in place on two refs
 * (`remoteCameraStreamsRef`/`remoteScreenStreamsRef`) from WebSocket/
 * WebRTC event callbacks — never from render — and mirrored into
 * `useState` right after each mutation with a fresh `Map` *value* (not
 * an updater function), so React's dev-mode double-invocation of
 * updater functions can't produce a duplicate `MediaStream`, and the
 * render path never reads a ref directly.
 */
export function useSfuSession(joinInfo: JoinRoomResponse | null): SfuSession {
  const [status, setStatus] = useState<SfuStatus>("connecting");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [myParticipantId, setMyParticipantId] = useState<number | null>(null);
  const [myRole, setMyRole] = useState<SfuRole | null>(null);
  const [participants, setParticipants] = useState<ParticipantInfo[]>([]);
  const [activeSpeakers, setActiveSpeakers] = useState<Set<number>>(new Set());
  const [raisedHands, setRaisedHands] = useState<Set<number>>(new Set());
  const [pausedVideoTrackIds, setPausedVideoTrackIds] = useState<Set<string>>(new Set());
  const [localStream, setLocalStream] = useState<MediaStream | null>(null);
  const [localScreenStream, setLocalScreenStream] = useState<MediaStream | null>(null);
  const [remoteCameraStreams, setRemoteCameraStreams] = useState<Map<number, MediaStream>>(new Map());
  const [remoteScreenStreams, setRemoteScreenStreams] = useState<Map<number, MediaStream>>(new Map());
  const [localNetworkQuality, setLocalNetworkQuality] = useState<NetworkQuality>("unknown");
  const [participantQuality, setParticipantQuality] = useState<Map<number, NetworkQuality>>(new Map());
  const [micEnabled, setMicEnabled] = useState(true);
  const [camEnabled, setCamEnabled] = useState(true);
  const [screenSharing, setScreenSharing] = useState(false);

  const remoteCameraStreamsRef = useRef<Map<number, MediaStream>>(new Map());
  const remoteScreenStreamsRef = useRef<Map<number, MediaStream>>(new Map());
  const wsRef = useRef<WebSocket | null>(null);
  const publisherRef = useRef<RTCPeerConnection | null>(null);
  const subscriberRef = useRef<RTCPeerConnection | null>(null);
  const screenTransceiverRef = useRef<RTCRtpTransceiver | null>(null);
  const midsRef = useRef<MidMapping[]>([]);
  const tracksRef = useRef<Map<string, TrackInfo>>(new Map());
  const myRoleRef = useRef<SfuRole | null>(null);
  const myParticipantIdRef = useRef<number | null>(null);
  const sendRef = useRef<(message: ClientMessage) => void>(() => {});

  const iceServersRef = useRef<RTCIceServer[]>([]);

  async function startPublishing(stream: MediaStream, pc: RTCPeerConnection, send: (m: ClientMessage) => void) {
    const [audio] = stream.getAudioTracks();
    const [video] = stream.getVideoTracks();
    if (audio) pc.addTransceiver(audio, { direction: "sendonly" });
    if (video) pc.addTransceiver(video, { direction: "sendonly", sendEncodings: SIMULCAST_ENCODINGS });
    const offer = await pc.createOffer();
    await pc.setLocalDescription(offer);
    send({ type: "publish_offer", sdp: pc.localDescription?.sdp ?? offer.sdp ?? "" });
  }

  useEffect(() => {
    if (!joinInfo) return;
    let cancelled = false;

    const ws = new WebSocket(joinInfo.signalling_url);
    wsRef.current = ws;
    const iceServers: RTCIceServer[] = joinInfo.ice_servers.map((s) => ({
      urls: s.urls,
      username: s.username,
      credential: s.credential,
    }));
    iceServersRef.current = iceServers;

    function send(message: ClientMessage) {
      if (ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(message));
    }
    sendRef.current = send;

    function removeRemoteTrack(participantId: number, screen: boolean, track: MediaStreamTrack) {
      const map = screen ? remoteScreenStreamsRef.current : remoteCameraStreamsRef.current;
      const stream = map.get(participantId);
      if (!stream) return;
      stream.removeTrack(track);
      if (stream.getTracks().length === 0) map.delete(participantId);
      const setMap = screen ? setRemoteScreenStreams : setRemoteCameraStreams;
      setMap(new Map(map));
    }

    const subscriber = new RTCPeerConnection({ iceServers });
    subscriberRef.current = subscriber;
    subscriber.ontrack = (event) => {
      const mapping = midsRef.current.find((m) => m.mid === event.transceiver.mid);
      const trackInfo = mapping ? tracksRef.current.get(mapping.track_id) : undefined;
      if (!trackInfo) return;
      const screen = isScreenShare(trackInfo.kind);
      const map = screen ? remoteScreenStreamsRef.current : remoteCameraStreamsRef.current;
      let stream = map.get(trackInfo.participant_id);
      if (!stream) {
        stream = new MediaStream();
        map.set(trackInfo.participant_id, stream);
      }
      stream.addTrack(event.track);
      event.track.onended = () => removeRemoteTrack(trackInfo.participant_id, screen, event.track);
      const setMap = screen ? setRemoteScreenStreams : setRemoteCameraStreams;
      setMap(new Map(map));
    };

    async function startLocalPublishing() {
      const stream = await openLocalMedia();
      if (!stream) {
        // Others can't see or hear this participant, but the room still
        // works for them: screen share sets up its own publisher.
        setErrorMessage(
          "Couldn't use your camera or microphone — check the browser's permission for this site. " +
            "Others can't see or hear you, but you can still share your screen.",
        );
        return;
      }
      if (cancelled) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }
      setLocalStream(stream);
      const publisher = new RTCPeerConnection({ iceServers });
      publisherRef.current = publisher;
      await startPublishing(stream, publisher, send);
    }

    async function handle(message: ServerMessage) {
      switch (message.type) {
        case "joined": {
          setMyParticipantId(message.participant_id);
          myParticipantIdRef.current = message.participant_id;
          setMyRole(message.role);
          myRoleRef.current = message.role;
          setParticipants(message.participants);
          for (const track of message.tracks) tracksRef.current.set(track.track_id, track);
          setStatus("connected");
          if (message.role === "host" || message.role === "speaker") await startLocalPublishing();
          break;
        }
        case "publish_answer":
          await publisherRef.current?.setRemoteDescription({ type: "answer", sdp: message.sdp });
          break;
        case "subscribe_offer": {
          midsRef.current = message.mids;
          await subscriber.setRemoteDescription({ type: "offer", sdp: message.sdp });
          const answer = await subscriber.createAnswer();
          await subscriber.setLocalDescription(answer);
          send({ type: "subscribe_answer", sdp: subscriber.localDescription?.sdp ?? answer.sdp ?? "" });
          break;
        }
        case "participant_joined":
          setParticipants((prev) => [...prev, message.participant]);
          break;
        case "participant_left":
          setParticipants((prev) => prev.filter((p) => p.participant_id !== message.participant_id));
          remoteCameraStreamsRef.current.delete(message.participant_id);
          remoteScreenStreamsRef.current.delete(message.participant_id);
          setRemoteCameraStreams(new Map(remoteCameraStreamsRef.current));
          setRemoteScreenStreams(new Map(remoteScreenStreamsRef.current));
          break;
        case "track_published":
          tracksRef.current.set(message.track.track_id, message.track);
          break;
        case "track_unpublished":
          tracksRef.current.delete(message.track_id);
          break;
        case "active_speakers":
          setActiveSpeakers(new Set(message.participant_ids));
          break;
        case "video_paused":
          setPausedVideoTrackIds((prev) => new Set(prev).add(message.track_id));
          break;
        case "video_resumed":
          setPausedVideoTrackIds((prev) => {
            const next = new Set(prev);
            next.delete(message.track_id);
            return next;
          });
          break;
        case "hand_raised":
          setRaisedHands((prev) => {
            const next = new Set(prev);
            if (message.raised) next.add(message.participant_id);
            else next.delete(message.participant_id);
            return next;
          });
          break;
        case "role_changed": {
          setParticipants((prev) =>
            prev.map((p) => (p.participant_id === message.participant_id ? { ...p, role: message.role } : p)),
          );
          if (message.participant_id === myParticipantIdRef.current) {
            setMyRole(message.role);
            const previousRole = myRoleRef.current;
            myRoleRef.current = message.role;
            const canPublishNow = message.role === "host" || message.role === "speaker";
            const couldPublishBefore = previousRole === "host" || previousRole === "speaker";
            if (canPublishNow && !couldPublishBefore && !publisherRef.current) {
              await startLocalPublishing();
            } else if (!canPublishNow && couldPublishBefore) {
              publisherRef.current?.close();
              publisherRef.current = null;
              setLocalStream((prev) => {
                prev?.getTracks().forEach((t) => t.stop());
                return null;
              });
            }
          }
          break;
        }
        case "muted_by_host":
          if (message.participant_id === myParticipantIdRef.current) {
            if (message.kind === "audio") setMicEnabled(!message.muted);
            else if (message.kind === "video") setCamEnabled(!message.muted);
          }
          break;
        case "removed_by_host":
          setErrorMessage("The host removed you from this session.");
          setStatus("closed");
          ws.close();
          break;
        case "ping":
          send({ type: "pong" });
          break;
        case "error":
          setErrorMessage(message.message);
          if (message.code === "invalid_token" || message.code === "room_full") setStatus("error");
          break;
      }
    }

    const SILENCE_TIMEOUT_MS = 30_000;
    let lastServerActivity = Date.now();
    const silenceTimer = window.setInterval(() => {
      if (Date.now() - lastServerActivity >= SILENCE_TIMEOUT_MS) {
        ws.close();
      }
    }, 5_000);

    let queue: Promise<void> = Promise.resolve();
    ws.onopen = () => {
      lastServerActivity = Date.now();
      if (myParticipantIdRef.current != null) {
        send({ type: "rejoin", token: joinInfo.token, participant_id: myParticipantIdRef.current });
      } else {
        send({ type: "join", token: joinInfo.token });
      }
    };
    ws.onmessage = (event) => {
      lastServerActivity = Date.now();
      const message: ServerMessage = JSON.parse(event.data);
      queue = queue.then(() => handle(message)).catch(() => undefined);
    };
    ws.onclose = () => {
      window.clearInterval(silenceTimer);
      if (!cancelled) setStatus((prev) => (prev === "error" ? prev : "closed"));
    };
    ws.onerror = () => {
      if (!cancelled) {
        setErrorMessage("Could not connect to the live session.");
        setStatus("error");
      }
    };

    return () => {
      cancelled = true;
      window.clearInterval(silenceTimer);
      ws.close();
      publisherRef.current?.close();
      subscriberRef.current?.close();
      setLocalStream((prev) => {
        prev?.getTracks().forEach((t) => t.stop());
        return null;
      });
      setLocalScreenStream((prev) => {
        prev?.getTracks().forEach((t) => t.stop());
        return null;
      });
    };
  }, [joinInfo]);

  const toggleMic = useCallback(() => {
    setMicEnabled((prev) => {
      const next = !prev;
      localStream?.getAudioTracks().forEach((t) => (t.enabled = next));
      return next;
    });
  }, [localStream]);

  const toggleCam = useCallback(() => {
    setCamEnabled((prev) => {
      const next = !prev;
      localStream?.getVideoTracks().forEach((t) => (t.enabled = next));
      return next;
    });
  }, [localStream]);

  const stopScreenShareRef = useRef<() => void>(() => {});

  const startScreenShare = useCallback(async () => {
    const role = myRoleRef.current;
    if (role !== "host" && role !== "speaker") return;
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getDisplayMedia({ video: true });
    } catch {
      // Cancelled in the browser's picker, or not allowed.
      return;
    }
    // No camera or microphone means no publisher yet; screen share alone
    // still gets one.
    let publisher = publisherRef.current;
    if (!publisher) {
      publisher = new RTCPeerConnection({ iceServers: iceServersRef.current });
      publisherRef.current = publisher;
    }
    const [track] = stream.getVideoTracks();
    if (!track) return;
    setLocalScreenStream(stream);
    track.onended = () => stopScreenShareRef.current();
    const transceiver = publisher.addTransceiver(track, { direction: "sendonly" });
    screenTransceiverRef.current = transceiver;
    const offer = await publisher.createOffer();
    await publisher.setLocalDescription(offer);
    sendRef.current({
      type: "publish_offer",
      sdp: publisher.localDescription?.sdp ?? offer.sdp ?? "",
      screen_mid: transceiver.mid ?? undefined,
    });
    setScreenSharing(true);
  }, []);

  const stopScreenShare = useCallback(() => {
    const publisher = publisherRef.current;
    const transceiver = screenTransceiverRef.current;
    setLocalScreenStream((prev) => {
      prev?.getTracks().forEach((t) => t.stop());
      return null;
    });
    if (publisher && transceiver) {
      transceiver.sender.track?.stop();
      transceiver.stop();
      publisher
        .createOffer()
        .then(async (offer) => {
          await publisher.setLocalDescription(offer);
          sendRef.current({ type: "publish_offer", sdp: publisher.localDescription?.sdp ?? offer.sdp ?? "" });
        })
        .catch(() => undefined);
    }
    screenTransceiverRef.current = null;
    setScreenSharing(false);
  }, []);

  useEffect(() => {
    stopScreenShareRef.current = stopScreenShare;
  }, [stopScreenShare]);

  const setVideoLayer = useCallback((layer: VideoLayer) => sendRef.current({ type: "set_video_layer", layer }), []);
  const raiseHand = useCallback((raised: boolean) => sendRef.current({ type: "raise_hand", raised }), []);
  const setParticipantRole = useCallback(
    (participantId: number, role: SfuRole) => sendRef.current({ type: "set_role", participant_id: participantId, role }),
    [],
  );
  const muteParticipant = useCallback(
    (participantId: number, kind: "audio" | "video", muted: boolean) =>
      sendRef.current({ type: "mute_participant", participant_id: participantId, kind, muted }),
    [],
  );
  const removeParticipant = useCallback(
    (participantId: number) => sendRef.current({ type: "remove_participant", participant_id: participantId }),
    [],
  );
  useEffect(() => {
    if (status !== "connected") return;
    const prevCounts = new Map<string, { lost: number; received: number }>();

    async function sampleStats() {
      const publisher = publisherRef.current;
      if (publisher && typeof publisher.getStats === "function") {
        try {
          const stats = await publisher.getStats();
          let rttMs = 0;
          let maxLossRatio = 0;
          let hasSample = false;
          stats.forEach((report) => {
            if (
              report.type === "candidate-pair" &&
              (report as RTCIceCandidatePairStats).state === "succeeded" &&
              typeof (report as RTCIceCandidatePairStats).currentRoundTripTime === "number"
            ) {
              rttMs = Math.max(rttMs, ((report as RTCIceCandidatePairStats).currentRoundTripTime ?? 0) * 1000);
              hasSample = true;
            } else if (report.type === "remote-inbound-rtp") {
              const r = report as { fractionLost?: number; roundTripTime?: number };
              if (typeof r.fractionLost === "number") {
                maxLossRatio = Math.max(maxLossRatio, r.fractionLost);
                hasSample = true;
              }
              if (typeof r.roundTripTime === "number") {
                rttMs = Math.max(rttMs, r.roundTripTime * 1000);
                hasSample = true;
              }
            }
          });
          if (hasSample) {
            setLocalNetworkQuality(classifyNetworkQuality(maxLossRatio, rttMs));
          }
        } catch {
          // PeerConnection may have closed between ticks.
        }
      }

      const subscriber = subscriberRef.current;
      if (subscriber && typeof subscriber.getStats === "function") {
        try {
          const stats = await subscriber.getStats();
          let subRttMs = 0;
          const nextMap = new Map<number, NetworkQuality>();

          stats.forEach((report) => {
            if (
              report.type === "candidate-pair" &&
              (report as RTCIceCandidatePairStats).state === "succeeded" &&
              typeof (report as RTCIceCandidatePairStats).currentRoundTripTime === "number"
            ) {
              subRttMs = Math.max(subRttMs, ((report as RTCIceCandidatePairStats).currentRoundTripTime ?? 0) * 1000);
            }
          });

          stats.forEach((report) => {
            if (report.type !== "inbound-rtp") return;
            const r = report as {
              id: string;
              mid?: string;
              packetsLost?: number;
              packetsReceived?: number;
            };
            if (!r.mid) return;
            const mapping = midsRef.current.find((m) => m.mid === r.mid);
            const trackInfo = mapping ? tracksRef.current.get(mapping.track_id) : undefined;
            if (!trackInfo) return;

            const lost = Math.max(0, r.packetsLost ?? 0);
            const received = Math.max(0, r.packetsReceived ?? 0);
            const prev = prevCounts.get(r.id);
            prevCounts.set(r.id, { lost, received });

            const deltaLost = prev ? Math.max(0, lost - prev.lost) : lost;
            const deltaReceived = prev ? Math.max(0, received - prev.received) : received;
            const total = deltaLost + deltaReceived;
            const lossRatio = total > 0 ? deltaLost / total : 0;
            const quality = classifyNetworkQuality(lossRatio, subRttMs);

            const existing = nextMap.get(trackInfo.participant_id);
            if (!existing || existing === "good" || (existing === "fair" && quality === "poor")) {
              nextMap.set(trackInfo.participant_id, quality);
            }
          });

          if (nextMap.size > 0) {
            setParticipantQuality(nextMap);
          }
        } catch {
          // PeerConnection may have closed between ticks.
        }
      }
    }

    const timer = window.setInterval(() => {
      void sampleStats();
    }, 4000);
    return () => window.clearInterval(timer);
  }, [status]);

  const leave = useCallback(() => {
    sendRef.current({ type: "leave" });
    wsRef.current?.close();
  }, []);

  return {
    status,
    errorMessage,
    myParticipantId,
    myRole,
    participants,
    activeSpeakers,
    raisedHands,
    pausedVideoTrackIds,
    localStream,
    localScreenStream,
    remoteCameraStreams,
    remoteScreenStreams,
    localNetworkQuality,
    participantQuality,
    micEnabled,
    camEnabled,
    screenSharing,
    toggleMic,
    toggleCam,
    startScreenShare,
    stopScreenShare,
    setVideoLayer,
    raiseHand,
    setParticipantRole,
    muteParticipant,
    removeParticipant,
    leave,
  };
}
