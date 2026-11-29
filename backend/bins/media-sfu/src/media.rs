//! What the engine forwards: whole frames (frame mode, str0m depacketises) or
//! RTP packets (RTP mode, forwarded as they arrive with header rewriting).

use str0m::format::{Codec, PayloadParams};
use str0m::media::{MediaData, Mid, Rid};
use str0m::rtp::{RtpPacket, SeqNo, Vp8Descriptor, Vp8Patch, Vp8PatchError};

pub enum MediaUnit {
    Frame(MediaData),
    Packet(PacketUnit),
}

/// An RTP packet from a publisher, with the stream context looked up once on arrival.
pub struct PacketUnit {
    pub mid: Mid,
    pub rid: Option<Rid>,
    pub params: PayloadParams,
    pub packet: RtpPacket,
    /// First packet of a keyframe: a subscriber may switch layers here.
    pub starts_keyframe: bool,
}

impl MediaUnit {
    pub fn mid(&self) -> Mid {
        match self {
            MediaUnit::Frame(frame) => frame.mid,
            MediaUnit::Packet(unit) => unit.mid,
        }
    }

    pub fn rid(&self) -> Option<Rid> {
        match self {
            MediaUnit::Frame(frame) => frame.rid,
            MediaUnit::Packet(unit) => unit.rid,
        }
    }

    /// A whole keyframe (frames) or the first packet of one (packets).
    pub fn is_keyframe_start(&self) -> bool {
        match self {
            MediaUnit::Frame(frame) => frame.is_keyframe(),
            MediaUnit::Packet(unit) => unit.starts_keyframe,
        }
    }

    /// Frame mode only: str0m saw a gap before this frame. In RTP mode losses
    /// are repaired end to end with NACK, so packets are always forwarded.
    pub fn is_contiguous(&self) -> bool {
        match self {
            MediaUnit::Frame(frame) => frame.contiguous,
            MediaUnit::Packet(_) => true,
        }
    }

    /// RTP audio-level extension (dBov, 0 is loudest), if the publisher sends it.
    pub fn audio_level(&self) -> Option<i8> {
        match self {
            MediaUnit::Frame(frame) => frame.ext_vals.audio_level,
            MediaUnit::Packet(unit) => unit.packet.header.ext_vals.audio_level,
        }
    }

    pub fn voice_activity(&self) -> Option<bool> {
        match self {
            MediaUnit::Frame(frame) => frame.ext_vals.voice_activity,
            MediaUnit::Packet(unit) => unit.packet.header.ext_vals.voice_activity,
        }
    }

    pub fn payload_len(&self) -> usize {
        match self {
            MediaUnit::Frame(frame) => frame.data.len(),
            MediaUnit::Packet(unit) => unit.packet.payload.len(),
        }
    }
}

/// Whether an RTP payload is the first packet of a keyframe. Only codecs the
/// SFU negotiates are recognised; others never start a layer switch.
pub fn starts_keyframe(codec: Codec, payload: &[u8]) -> bool {
    match codec {
        Codec::Vp8 => Vp8Descriptor::parse(payload)
            .is_ok_and(|descriptor| descriptor.starts_keyframe(payload)),
        Codec::H264 => h264_starts_keyframe(payload),
        _ => false,
    }
}

/// RFC 6184: an IDR slice or SPS, alone, inside a STAP-A, or at the start of
/// an FU-A fragmented IDR.
fn h264_starts_keyframe(payload: &[u8]) -> bool {
    const IDR: u8 = 5;
    const SPS: u8 = 7;
    const STAP_A: u8 = 24;
    const FU_A: u8 = 28;

    let Some(&header) = payload.first() else {
        return false;
    };
    match header & 0x1f {
        IDR | SPS => true,
        STAP_A => {
            let mut rest = &payload[1..];
            while let [high, low, nal, ..] = rest {
                if matches!(nal & 0x1f, IDR | SPS) {
                    return true;
                }
                let size = usize::from(u16::from_be_bytes([*high, *low]));
                rest = rest.get(2 + size..).unwrap_or(&[]);
            }
            false
        }
        FU_A => payload
            .get(1)
            .is_some_and(|fu| fu & 0x80 != 0 && fu & 0x1f == IDR),
        _ => false,
    }
}

/// Keeps an outgoing stream's sequence numbers continuous when its source
/// changes (a simulcast layer switch), while preserving gaps within one source
/// so the subscriber can NACK them.
#[derive(Debug, Default)]
pub struct SequenceRewriter {
    offset: i128,
    highest: Option<u64>,
}

impl SequenceRewriter {
    pub fn rewrite(&mut self, input: SeqNo, switched: bool) -> SeqNo {
        let input = i128::from(*input);
        if switched && let Some(highest) = self.highest {
            self.offset = i128::from(highest) + 1 - input;
        }
        let output = u64::try_from(input + self.offset).unwrap_or(0);
        self.highest = Some(self.highest.map_or(output, |highest| highest.max(output)));
        SeqNo::from(output)
    }
}

/// Keeps VP8 PictureID and TL0PICIDX continuous across simulcast layer
/// switches. Each layer numbers its frames independently; without rewriting,
/// a switch looks like lost or reordered frames and decoders ask for keyframes.
#[derive(Debug, Default)]
pub struct Vp8Rewriter {
    picture_offset: i32,
    last_picture_id: Option<u16>,
    tl0_offset: i32,
    last_tl0_pic_idx: Option<u8>,
}

/// A descriptor rewrite for one packet.
#[derive(Debug)]
pub struct Vp8Rewrite {
    pub patch: Vp8Patch,
    pub picture_id: Option<u16>,
    pub tl0_pic_idx: Option<u8>,
}

impl Vp8Rewriter {
    /// Returns a patch when this packet's descriptor needs rewriting; `None`
    /// while the source has never switched (values pass through unchanged).
    pub fn rewrite(&mut self, payload: &[u8], switched: bool) -> Option<Vp8Rewrite> {
        let descriptor = Vp8Descriptor::parse(payload).ok()?;
        let picture_in = descriptor.picture_id();
        let tl0_in = descriptor.tl0_pic_idx();
        if switched {
            if let (Some(last), Some(input)) = (self.last_picture_id, picture_in) {
                self.picture_offset = i32::from(last) + 1 - i32::from(input);
            }
            if let (Some(last), Some(input)) = (self.last_tl0_pic_idx, tl0_in) {
                self.tl0_offset = i32::from(last) + 1 - i32::from(input);
            }
        }

        // 15-bit PictureIDs wrap at 2^15; the descriptor's width is private, so
        // fall back to 7 bits when the builder says the value does not fit.
        let picture_out = picture_in
            .map(|input| wrap_u16((i32::from(input) + self.picture_offset).rem_euclid(1 << 15)));
        let tl0_out =
            tl0_in.map(|input| wrap_u8((i32::from(input) + self.tl0_offset).rem_euclid(1 << 8)));

        let needs_patch = (picture_in.is_some() && self.picture_offset != 0)
            || (tl0_in.is_some() && self.tl0_offset != 0);
        if !needs_patch {
            self.last_picture_id = picture_out.or(self.last_picture_id);
            self.last_tl0_pic_idx = tl0_out.or(self.last_tl0_pic_idx);
            return None;
        }

        let build = |picture: Option<u16>| {
            let mut builder = descriptor.patch();
            if let Some(picture) = picture {
                builder = builder.picture_id(picture);
            }
            if let Some(tl0) = tl0_out {
                builder = builder.tl0_pic_idx(tl0);
            }
            builder.build()
        };
        let (patch, picture_sent) = match build(picture_out) {
            Ok(patch) => (patch, picture_out),
            Err(Vp8PatchError::PictureIdTooLarge) => {
                let short = picture_out.map(|picture| picture % (1 << 7));
                (build(short).ok()?, short)
            }
            Err(_) => return None,
        };
        self.last_picture_id = picture_sent.or(self.last_picture_id);
        self.last_tl0_pic_idx = tl0_out.or(self.last_tl0_pic_idx);
        Some(Vp8Rewrite {
            patch,
            picture_id: picture_sent,
            tl0_pic_idx: tl0_out,
        })
    }
}

fn wrap_u16(value: i32) -> u16 {
    u16::try_from(value).unwrap_or(0)
}

fn wrap_u8(value: i32) -> u8 {
    u8::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vp8_keyframe_starts() {
        // Descriptor: S=1, PID=0, no extensions. Payload header bit 0 = 0 means keyframe.
        assert!(starts_keyframe(Codec::Vp8, &[0x10, 0x10, 0, 0]));
        assert!(
            !starts_keyframe(Codec::Vp8, &[0x10, 0x11, 0, 0]),
            "interframe"
        );
        assert!(
            !starts_keyframe(Codec::Vp8, &[0x00, 0x10, 0, 0]),
            "not a partition start"
        );
        assert!(!starts_keyframe(Codec::Opus, &[0x10, 0x10]));
    }

    #[test]
    fn detects_h264_keyframe_starts() {
        assert!(starts_keyframe(Codec::H264, &[0x65, 0x88]), "IDR");
        assert!(starts_keyframe(Codec::H264, &[0x67, 0x42]), "SPS");
        assert!(
            !starts_keyframe(Codec::H264, &[0x41, 0x9a]),
            "non-IDR slice"
        );
        // STAP-A carrying SPS (size 2) and PPS (size 2).
        assert!(starts_keyframe(
            Codec::H264,
            &[0x78, 0, 2, 0x67, 0x42, 0, 2, 0x68, 0xce]
        ));
        assert!(!starts_keyframe(Codec::H264, &[0x78, 0, 2, 0x68, 0xce]));
        // FU-A: start of an IDR, then a middle fragment.
        assert!(starts_keyframe(Codec::H264, &[0x7c, 0x85, 0x88]));
        assert!(!starts_keyframe(Codec::H264, &[0x7c, 0x05, 0x88]));
        assert!(!starts_keyframe(Codec::H264, &[]));
    }

    #[test]
    fn sequence_numbers_continue_across_switches_and_keep_gaps() {
        let mut rewriter = SequenceRewriter::default();
        let out =
            |r: &mut SequenceRewriter, seq: u64, switched| *r.rewrite(SeqNo::from(seq), switched);

        assert_eq!(out(&mut rewriter, 1_000, false), 1_000);
        assert_eq!(out(&mut rewriter, 1_001, false), 1_001);
        // A loss within the same layer stays a gap.
        assert_eq!(out(&mut rewriter, 1_003, false), 1_003);
        // Switch to a layer numbered far away: continue right after the highest sent.
        assert_eq!(out(&mut rewriter, 50_000, true), 1_004);
        assert_eq!(out(&mut rewriter, 50_001, false), 1_005);
        // A late packet from before the switch point maps below the highest, not above.
        assert_eq!(out(&mut rewriter, 49_999, false), 1_003);
        assert_eq!(out(&mut rewriter, 50_002, false), 1_006);
    }

    /// VP8 payload with X, S set; 15-bit PictureID, TL0PICIDX and a TID byte.
    fn vp8_long(picture_id: u16, tl0: u8, keyframe: bool) -> Vec<u8> {
        vec![
            0x90,
            0xe0,
            0x80 | (picture_id >> 8) as u8,
            picture_id as u8,
            tl0,
            0x00,
            if keyframe { 0x10 } else { 0x11 },
        ]
    }

    /// VP8 payload with a 7-bit PictureID only.
    fn vp8_short(picture_id: u8) -> Vec<u8> {
        vec![0x90, 0x80, picture_id & 0x7f, 0x11]
    }

    #[test]
    fn vp8_ids_pass_through_until_a_switch_then_continue() {
        let mut rewriter = Vp8Rewriter::default();
        assert!(
            rewriter
                .rewrite(&vp8_long(1_000, 10, true), false)
                .is_none()
        );
        assert!(
            rewriter
                .rewrite(&vp8_long(1_001, 11, false), false)
                .is_none()
        );

        // New layer numbered far away: its first frame continues the old numbering.
        let switched = rewriter
            .rewrite(&vp8_long(20_000, 200, true), true)
            .expect("patch after switch");
        assert_eq!(switched.picture_id, Some(1_002));
        assert_eq!(switched.tl0_pic_idx, Some(12));

        let next = rewriter
            .rewrite(&vp8_long(20_001, 201, false), false)
            .expect("offset stays");
        assert_eq!(next.picture_id, Some(1_003));
        assert_eq!(next.tl0_pic_idx, Some(13));
    }

    #[test]
    fn vp8_ids_wrap_within_their_field_width() {
        let mut rewriter = Vp8Rewriter::default();
        assert!(
            rewriter
                .rewrite(&vp8_long(32_767, 255, true), false)
                .is_none()
        );
        let wrapped = rewriter
            .rewrite(&vp8_long(5, 7, true), true)
            .expect("patch after switch");
        assert_eq!(wrapped.picture_id, Some(0));
        assert_eq!(wrapped.tl0_pic_idx, Some(0));

        let mut short = Vp8Rewriter::default();
        assert!(short.rewrite(&vp8_short(126), false).is_none());
        // 127 + 1 does not fit 7 bits: wraps to 0.
        let first = short.rewrite(&vp8_short(40), true).expect("patch");
        assert_eq!(first.picture_id, Some(127));
        let second = short.rewrite(&vp8_short(41), false).expect("patch");
        assert_eq!(second.picture_id, Some(0));
    }

    #[test]
    fn non_vp8_payloads_are_left_alone() {
        assert!(Vp8Rewriter::default().rewrite(&[], true).is_none());
    }
}
