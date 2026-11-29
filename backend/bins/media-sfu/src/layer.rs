//! Simulcast layer selection and RTP time continuity for one subscription.

use std::time::Instant;

use str0m::media::MediaTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerDecision {
    /// Forward on the layer already being sent.
    Forward,
    /// Start sending this layer from this frame on.
    Switch,
    Drop,
}

/// Decides what to do with a frame from simulcast layer `incoming`.
///
/// A subscriber stays on its current layer until a keyframe arrives on the
/// desired one, so switches never show a broken picture. Before any layer is
/// chosen, the first keyframe on any layer is taken, so video starts quickly
/// even if the preferred layer is not being sent.
pub fn choose_layer<R: PartialEq>(
    current: Option<&R>,
    desired: &R,
    incoming: &R,
    keyframe: bool,
) -> LayerDecision {
    match current {
        Some(current) if current == incoming => LayerDecision::Forward,
        Some(_) if incoming == desired && keyframe => LayerDecision::Switch,
        Some(_) => LayerDecision::Drop,
        None if incoming == desired || keyframe => LayerDecision::Switch,
        None => LayerDecision::Drop,
    }
}

/// Every simulcast RID a publisher may send, lowest first.
pub const SIMULCAST_RIDS: [&str; 3] = ["l", "m", "h"];

/// Which layers to ask a publisher for a keyframe on, for a subscription
/// currently on `current` (if any).
///
/// Once a layer is chosen, only that one. Before that, every layer: the
/// preferred one may not be sent at all — browsers drop the top layer for
/// small cameras (Chrome sends no `h` below 960×540) and under CPU or
/// bandwidth limits — and asking only for it would leave a new viewer
/// waiting for the publisher's next periodic keyframe, which some encoders
/// never send unprompted. `choose_layer` starts on whichever arrives first.
pub fn keyframe_layers<R: Clone>(current: Option<&R>, all: &[R]) -> Vec<R> {
    match current {
        Some(current) => vec![current.clone()],
        None => all.to_vec(),
    }
}

/// Simulcast layers are separate RTP streams with unrelated timestamp
/// offsets. When a subscription switches layers, this shifts incoming media
/// time so the outgoing stream continues from where it left off, advanced by
/// the wall-clock time that passed.
#[derive(Debug, Default)]
pub struct TimestampRewriter {
    offset: i128,
    last: Option<(MediaTime, Instant)>,
}

impl TimestampRewriter {
    pub fn rewrite(&mut self, time: MediaTime, arrival: Instant, switched: bool) -> MediaTime {
        let hz = time.frequency();
        let numer = i128::from(time.numer());
        if switched && let Some((last_time, last_arrival)) = self.last {
            let elapsed_micros =
                i128::try_from(arrival.saturating_duration_since(last_arrival).as_micros())
                    .unwrap_or(i128::MAX / 2);
            let ticks = (elapsed_micros * i128::from(hz.get()) / 1_000_000).max(1);
            self.offset = i128::from(last_time.rebase(hz).numer()) + ticks - numer;
        }
        let rewritten = MediaTime::new(u64::try_from(numer + self.offset).unwrap_or(0), hz);
        self.last = Some((rewritten, arrival));
        rewritten
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use str0m::media::Frequency;

    use super::*;

    #[test]
    fn stays_on_current_layer_until_desired_keyframe() {
        let (low, high) = ("l", "h");
        assert_eq!(
            choose_layer(Some(&low), &high, &low, false),
            LayerDecision::Forward
        );
        assert_eq!(
            choose_layer(Some(&low), &high, &high, false),
            LayerDecision::Drop
        );
        assert_eq!(
            choose_layer(Some(&low), &high, &high, true),
            LayerDecision::Switch
        );
        assert_eq!(
            choose_layer(Some(&high), &high, &low, true),
            LayerDecision::Drop
        );
    }

    #[test]
    fn starts_on_desired_layer_or_first_keyframe() {
        let (low, medium, high) = ("l", "m", "h");
        assert_eq!(
            choose_layer(None, &high, &high, false),
            LayerDecision::Switch
        );
        assert_eq!(choose_layer(None, &high, &low, true), LayerDecision::Switch);
        assert_eq!(
            choose_layer(None, &high, &medium, false),
            LayerDecision::Drop
        );
    }

    #[test]
    fn asks_every_layer_for_a_keyframe_until_one_is_chosen() {
        assert_eq!(keyframe_layers(None, &SIMULCAST_RIDS), vec!["l", "m", "h"]);
        assert_eq!(keyframe_layers(Some(&"m"), &SIMULCAST_RIDS), vec!["m"]);
    }

    #[test]
    fn keeps_media_time_continuous_across_layer_switches() {
        let hz = Frequency::NINETY_KHZ;
        let start = Instant::now();
        let mut rewriter = TimestampRewriter::default();

        // Low layer at an arbitrary offset: passes through unchanged.
        let first = rewriter.rewrite(MediaTime::new(1_000_000, hz), start, false);
        assert_eq!(first.numer(), 1_000_000);
        let second = rewriter.rewrite(
            MediaTime::new(1_003_000, hz),
            start + Duration::from_millis(33),
            false,
        );
        assert_eq!(second.numer(), 1_003_000);

        // Switch to a layer whose clock is far away; 33 ms later → +2,970 ticks.
        let switched = rewriter.rewrite(
            MediaTime::new(9_000_000, hz),
            start + Duration::from_millis(66),
            true,
        );
        assert_eq!(switched.numer(), 1_003_000 + 2_970);

        // Subsequent frames on the new layer keep the same offset.
        let next = rewriter.rewrite(
            MediaTime::new(9_003_000, hz),
            start + Duration::from_millis(99),
            false,
        );
        assert_eq!(next.numer(), 1_003_000 + 2_970 + 3_000);
    }
}
