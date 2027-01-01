//! Choosing which published tracks a room forwards (PLAN.md §7):
//! top-N audio by loudness and last-N video by recent speech, so the cost of a
//! large class grows with what people can see and hear, not with room size.

use std::time::{Duration, Instant};

use mlms_live::{ParticipantId, TrackKind};

/// Audio at or above this level (dBov, 0 is loudest) counts as speech.
const SPEECH_DBOV: i8 = -50;
/// Weight of each new audio level in the smoothed loudness.
const SMOOTHING: f32 = 0.2;
/// A participant who spoke within this window is an active speaker.
const ACTIVE_SPEAKER_WINDOW: Duration = Duration::from_secs(1);

/// Smoothed loudness of one audio track, fed from the RTP audio-level extension.
#[derive(Debug, Clone, Copy, Default)]
pub struct Loudness {
    /// 0 (silence) to 127 (loudest); `None` until a level arrives.
    level: Option<f32>,
    last_speech: Option<Instant>,
}

impl Loudness {
    /// `dbov` as carried by the extension: -127 (silence) to 0 (loudest).
    pub fn observe(&mut self, dbov: i8, voice_activity: Option<bool>, now: Instant) {
        let sample = f32::from(dbov.clamp(-127, 0)) + 127.0;
        self.level = Some(match self.level {
            Some(level) => level + SMOOTHING * (sample - level),
            None => sample,
        });
        if dbov >= SPEECH_DBOV && voice_activity != Some(false) {
            self.last_speech = Some(now);
        }
    }

    pub fn level(&self) -> Option<f32> {
        self.level
    }

    pub fn last_speech(&self) -> Option<Instant> {
        self.last_speech
    }
}

/// One published track in a room, as seen by the selection.
#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    pub participant: ParticipantId,
    pub host: bool,
    pub kind: TrackKind,
    /// Loudness of this participant's audio (for video: their audio track's).
    pub loudness: Loudness,
}

/// Returns, for each candidate in order, whether it is forwarded.
///
/// - Audio: all tracks when there are at most `top_n_audio` (0 = no limit);
///   otherwise the loudest `top_n_audio`, plus tracks that have not reported
///   a level (clients without the audio-level extension are never muted).
/// - Video: all tracks when there are at most `last_n_video` (0 = no limit);
///   otherwise tracks of the first `last_n_video` participants ordered hosts
///   first, then by most recent speech, then by join order.
pub fn select(candidates: &[Candidate], top_n_audio: usize, last_n_video: usize) -> Vec<bool> {
    let mut forwarded = vec![false; candidates.len()];

    let audio: Vec<usize> = indices(candidates, TrackKind::Audio);
    if top_n_audio == 0 || audio.len() <= top_n_audio {
        audio.iter().for_each(|&i| forwarded[i] = true);
    } else {
        let mut heard: Vec<usize> = audio
            .iter()
            .copied()
            .filter(|&i| {
                if candidates[i].loudness.level().is_none() {
                    forwarded[i] = true;
                    false
                } else {
                    true
                }
            })
            .collect();
        heard.sort_by(|&a, &b| {
            let level = |i: usize| candidates[i].loudness.level().unwrap_or(0.0);
            level(b).total_cmp(&level(a))
        });
        heard
            .iter()
            .take(top_n_audio)
            .for_each(|&i| forwarded[i] = true);
    }

    // A screen share shares its owner's video slot rather than a video slot
    // of its own — its `TrackCandidate` is tagged `ScreenShare`, but it
    // rides along with whichever last-N decision covers that participant's
    // camera (see `select`'s per-participant `chosen` grouping below).
    let video: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.kind, TrackKind::Video | TrackKind::ScreenShare))
        .map(|(i, _)| i)
        .collect();
    if last_n_video == 0 || video.len() <= last_n_video {
        video.iter().for_each(|&i| forwarded[i] = true);
    } else {
        let mut ranked = video;
        // Stable sort keeps join order among equals.
        ranked.sort_by(|&a, &b| {
            let (a, b) = (&candidates[a], &candidates[b]);
            b.host
                .cmp(&a.host)
                .then_with(|| b.loudness.last_speech().cmp(&a.loudness.last_speech()))
        });
        let mut chosen: Vec<ParticipantId> = Vec::new();
        for i in ranked {
            let participant = candidates[i].participant;
            if !chosen.contains(&participant) {
                if chosen.len() == last_n_video {
                    continue;
                }
                chosen.push(participant);
            }
            forwarded[i] = true;
        }
    }
    forwarded
}

/// Participants whose forwarded audio carried speech recently, loudest first.
pub fn active_speakers(
    candidates: &[Candidate],
    forwarded: &[bool],
    now: Instant,
) -> Vec<ParticipantId> {
    let mut speakers: Vec<&Candidate> = candidates
        .iter()
        .zip(forwarded)
        .filter(|(candidate, forwarded)| {
            **forwarded
                && candidate.kind == TrackKind::Audio
                && candidate
                    .loudness
                    .last_speech()
                    .is_some_and(|at| now.saturating_duration_since(at) <= ACTIVE_SPEAKER_WINDOW)
        })
        .map(|(candidate, _)| candidate)
        .collect();
    speakers.sort_by(|a, b| {
        let level = |c: &Candidate| c.loudness.level().unwrap_or(0.0);
        level(b).total_cmp(&level(a))
    });
    let mut ids: Vec<ParticipantId> = speakers.iter().map(|c| c.participant).collect();
    ids.dedup();
    ids
}

fn indices(candidates: &[Candidate], kind: TrackKind) -> Vec<usize> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.kind == kind)
        .map(|(i, _)| i)
        .collect()
}

/// Minimum estimated downlink bandwidth (bits/sec) to sustain each simulcast layer.
const HIGH_LAYER_MIN_BPS: u64 = 900_000;
const MEDIUM_LAYER_MIN_BPS: u64 = 350_000;
/// Headroom required before stepping up to avoid rapid oscillation.
const STEP_UP_HEADROOM_BPS: u64 = 100_000;
/// Time bandwidth must stay below the current layer's floor before stepping down.
const STEP_DOWN_HOLD: Duration = Duration::from_secs(2);
/// Time bandwidth must stay above the next layer's threshold before stepping up.
const STEP_UP_HOLD: Duration = Duration::from_secs(6);

/// Congestion-driven simulcast layer selector per subscriber.
///
/// Steps down quickly (after 2s below the current layer's target bitrate) and
/// steps up more slowly (after 6s above the next layer's bitrate plus headroom).
#[derive(Debug, Clone)]
pub struct LayerSelector {
    current: mlms_live::VideoLayer,
    below_since: Option<Instant>,
    above_since: Option<Instant>,
}

impl Default for LayerSelector {
    fn default() -> Self {
        Self::new(mlms_live::VideoLayer::High)
    }
}

impl LayerSelector {
    pub fn new(initial: mlms_live::VideoLayer) -> Self {
        Self {
            current: initial,
            below_since: None,
            above_since: None,
        }
    }

    pub fn current(&self) -> mlms_live::VideoLayer {
        self.current
    }

    /// Feeds a new TWCC bandwidth estimate (bits/sec) and returns `Some(layer)`
    /// if the chosen simulcast layer changed.
    pub fn observe_bwe(&mut self, bps: u64, now: Instant) -> Option<mlms_live::VideoLayer> {
        use mlms_live::VideoLayer;

        let floor = match self.current {
            VideoLayer::High => HIGH_LAYER_MIN_BPS,
            VideoLayer::Medium => MEDIUM_LAYER_MIN_BPS,
            VideoLayer::Low => 0,
        };

        if bps < floor {
            self.above_since = None;
            let started = *self.below_since.get_or_insert(now);
            if now.saturating_duration_since(started) >= STEP_DOWN_HOLD {
                let next = match self.current {
                    VideoLayer::High => VideoLayer::Medium,
                    VideoLayer::Medium | VideoLayer::Low => VideoLayer::Low,
                };
                self.current = next;
                self.below_since = None;
                return Some(next);
            }
            return None;
        }
        self.below_since = None;

        let next_up = match self.current {
            VideoLayer::Low => Some((VideoLayer::Medium, MEDIUM_LAYER_MIN_BPS + STEP_UP_HEADROOM_BPS)),
            VideoLayer::Medium => Some((VideoLayer::High, HIGH_LAYER_MIN_BPS + STEP_UP_HEADROOM_BPS)),
            VideoLayer::High => None,
        };

        if let Some((target, threshold)) = next_up {
            if bps >= threshold {
                let started = *self.above_since.get_or_insert(now);
                if now.saturating_duration_since(started) >= STEP_UP_HOLD {
                    self.current = target;
                    self.above_since = None;
                    return Some(target);
                }
            } else {
                self.above_since = None;
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_selector_steps_down_after_2s_and_steps_up_more_slowly() {
        use mlms_live::VideoLayer;

        let start = Instant::now();
        let mut selector = LayerSelector::new(VideoLayer::High);

        // Brief dip under 2s must not step down.
        assert_eq!(selector.observe_bwe(400_000, start), None);
        assert_eq!(
            selector.observe_bwe(400_000, start + Duration::from_millis(1_500)),
            None
        );
        assert_eq!(selector.current(), VideoLayer::High);

        // Sustained drop for >= 2s steps down High -> Medium.
        assert_eq!(
            selector.observe_bwe(400_000, start + Duration::from_secs(2)),
            Some(VideoLayer::Medium)
        );

        // Sustained drop below Medium floor steps down Medium -> Low.
        let t_low = start + Duration::from_secs(3);
        assert_eq!(selector.observe_bwe(200_000, t_low), None);
        assert_eq!(
            selector.observe_bwe(200_000, t_low + Duration::from_secs(2)),
            Some(VideoLayer::Low)
        );

        // Recovery waits for the slower 6s step-up hold.
        let t_rec = t_low + Duration::from_secs(3);
        assert_eq!(selector.observe_bwe(1_200_000, t_rec), None);
        assert_eq!(
            selector.observe_bwe(1_200_000, t_rec + Duration::from_secs(5)),
            None
        );
        assert_eq!(
            selector.observe_bwe(1_200_000, t_rec + Duration::from_secs(6)),
            Some(VideoLayer::Medium)
        );

        // Another 6s at high bandwidth steps up Medium -> High.
        let t_hi = t_rec + Duration::from_secs(7);
        assert_eq!(selector.observe_bwe(1_200_000, t_hi), None);
        assert_eq!(
            selector.observe_bwe(1_200_000, t_hi + Duration::from_secs(6)),
            Some(VideoLayer::High)
        );
    }

    fn heard(dbov: i8, at: Instant) -> Loudness {
        let mut loudness = Loudness::default();
        loudness.observe(dbov, None, at);
        loudness
    }

    fn candidate(participant: ParticipantId, kind: TrackKind, loudness: Loudness) -> Candidate {
        Candidate {
            participant,
            host: false,
            kind,
            loudness,
        }
    }

    #[test]
    fn smooths_levels_and_notes_speech() {
        let now = Instant::now();
        let mut loudness = Loudness::default();
        loudness.observe(-127, None, now);
        assert_eq!(loudness.level(), Some(0.0));
        assert!(loudness.last_speech().is_none());
        loudness.observe(-10, Some(true), now);
        let level = loudness.level().expect("level");
        assert!((level - 23.4).abs() < 0.01, "{level}");
        assert_eq!(loudness.last_speech(), Some(now));

        let mut muted = Loudness::default();
        muted.observe(-5, Some(false), now);
        assert!(
            muted.last_speech().is_none(),
            "voice activity flag says silence"
        );
    }

    #[test]
    fn forwards_everything_under_the_limits() {
        let now = Instant::now();
        let candidates = [
            candidate(1, TrackKind::Audio, heard(-60, now)),
            candidate(1, TrackKind::Video, heard(-60, now)),
            candidate(2, TrackKind::Audio, Loudness::default()),
        ];
        assert_eq!(select(&candidates, 3, 9), vec![true; 3]);
        assert_eq!(select(&candidates, 0, 0), vec![true; 3]);
    }

    #[test]
    fn keeps_the_loudest_audio_and_never_mutes_unmeasured_tracks() {
        let now = Instant::now();
        let candidates = [
            candidate(1, TrackKind::Audio, heard(-70, now)),
            candidate(2, TrackKind::Audio, heard(-10, now)),
            candidate(3, TrackKind::Audio, heard(-40, now)),
            candidate(4, TrackKind::Audio, Loudness::default()),
        ];
        assert_eq!(select(&candidates, 2, 9), vec![false, true, true, true]);
    }

    #[test]
    fn video_goes_to_hosts_then_recent_speakers() {
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let mut host = candidate(1, TrackKind::Video, Loudness::default());
        host.host = true;
        let candidates = [
            host,
            candidate(2, TrackKind::Video, heard(-20, start)),
            candidate(3, TrackKind::Video, heard(-20, later)),
            candidate(4, TrackKind::Video, heard(-90, later)),
        ];
        assert_eq!(select(&candidates, 3, 2), vec![true, false, true, false]);
        assert_eq!(select(&candidates, 3, 3), vec![true, true, true, false]);
    }

    #[test]
    fn a_participants_screen_share_follows_their_camera() {
        let now = Instant::now();
        let candidates = [
            candidate(1, TrackKind::Video, heard(-20, now)),
            candidate(1, TrackKind::ScreenShare, heard(-20, now)),
            candidate(2, TrackKind::Video, Loudness::default()),
        ];
        assert_eq!(select(&candidates, 3, 1), vec![true, true, false]);
    }

    #[test]
    fn active_speakers_are_recent_forwarded_audio_loudest_first() {
        let now = Instant::now();
        let long_ago = now.checked_sub(Duration::from_secs(10)).unwrap_or(now);
        let candidates = [
            candidate(1, TrackKind::Audio, heard(-30, now)),
            candidate(2, TrackKind::Audio, heard(-10, now)),
            candidate(3, TrackKind::Audio, heard(-10, long_ago)),
            candidate(4, TrackKind::Audio, heard(-5, now)),
        ];
        let forwarded = [true, true, true, false];
        assert_eq!(active_speakers(&candidates, &forwarded, now), vec![2, 1]);
    }
}
