// SPDX-License-Identifier: AGPL-3.0-or-later
//! The live-occurrence count lent to a frame for one transition (FR-013).

use filament_exact::{Integer, LimitKind, Needed, Stop};

use crate::session::SessionLimits;

/// The live-occurrence count and limit a session lends to one frame transition.
///
/// A body uses this context to count calls it evaluates within one transition.
/// Calls opened with [`Self::open`] remain counted across later transitions
/// until the body closes them. A nested session can inherit the current count
/// with [`Self::nested`], then report its peak with [`Self::reach`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveContext {
    live: u64,
    limit: u64,
    peak: u64,
    open_frames: u64,
    open_occurrences: u64,
    /// The frames held open when an `open` was last refused.
    refused_at: Option<u64>,
}

impl LiveContext {
    /// Make a context for a body called outside any session.
    ///
    /// The count and peak start at zero. Calls opened by the body are bounded
    /// by `limit` and belong only to this direct call.
    #[must_use]
    pub const fn new(limit: u64) -> Self {
        Self {
            live: 0,
            limit,
            peak: 0,
            open_frames: 0,
            open_occurrences: 0,
            refused_at: None,
        }
    }

    /// The current live-occurrence count.
    #[must_use]
    pub const fn live(&self) -> u64 {
        self.live
    }

    /// The live-occurrence limit this context enforces.
    #[must_use]
    pub const fn limit(&self) -> u64 {
        self.limit
    }

    /// The largest live-occurrence count reached through this context.
    #[must_use]
    pub const fn peak(&self) -> u64 {
        self.peak
    }

    /// Count a frame opened inside this transition.
    ///
    /// The frame's occurrence count includes one for the frame itself. On
    /// success, returns that count for a later matching [`Self::close`]. If
    /// adding it would exceed the limit or overflow, the context is unchanged
    /// and the live-occurrence stop is returned.
    pub fn open(&mut self, occurrences: &Integer) -> Result<u64, Stop> {
        let opened = self.try_open(occurrences);
        if opened.is_err() {
            self.refused_at = Some(self.open_frames);
        }
        opened
    }

    fn try_open(&mut self, occurrences: &Integer) -> Result<u64, Stop> {
        let Some(occurrences_u64) = occurrences.to_u64() else {
            return Err(self.incomplete(occurrences));
        };
        let Some(live) = self.live.checked_add(occurrences_u64) else {
            return Err(self.incomplete(occurrences));
        };
        if live > self.limit {
            return Err(self.incomplete(occurrences));
        }
        let Some(open_frames) = self.open_frames.checked_add(1) else {
            return Err(self.incomplete(occurrences));
        };
        let Some(open_occurrences) = self.open_occurrences.checked_add(occurrences_u64) else {
            return Err(self.incomplete(occurrences));
        };

        self.live = live;
        self.peak = self.peak.max(live);
        self.open_frames = open_frames;
        self.open_occurrences = open_occurrences;
        Ok(occurrences_u64)
    }

    /// Remove a frame previously returned by [`Self::open`].
    ///
    /// `occurrences` must be the value returned by a matching `open` in this
    /// context; violating this invariant panics.
    pub fn close(&mut self, occurrences: u64) {
        self.live = self
            .live
            .checked_sub(occurrences)
            .expect("a closed frame was previously opened");
        self.open_occurrences = self
            .open_occurrences
            .checked_sub(occurrences)
            .expect("a closed frame was previously opened");
        self.open_frames = self
            .open_frames
            .checked_sub(1)
            .expect("a closed frame was previously opened");
    }

    /// The limits a nested session must use at this point in the transition.
    #[must_use]
    pub const fn nested(&self) -> SessionLimits {
        SessionLimits {
            live_occurrences: self.limit,
            held: self.live,
            held_frames: self.open_frames,
        }
    }

    /// Include a nested evaluation's peak in this context's peak.
    pub fn reach(&mut self, peak: u64) {
        self.peak = self.peak.max(peak);
    }

    pub(crate) const fn for_transition(
        live: u64,
        limit: u64,
        open_frames: u64,
        open_occurrences: u64,
    ) -> Self {
        Self {
            live,
            limit,
            peak: live,
            open_frames,
            open_occurrences,
            refused_at: None,
        }
    }

    pub(crate) const fn open_frames(&self) -> u64 {
        self.open_frames
    }

    /// The frames held open when the stop arose: those held at the last
    /// refused `open`, else those held now.
    pub(crate) const fn frames_at_stop(&self) -> u64 {
        match self.refused_at {
            Some(frames) => frames,
            None => self.open_frames,
        }
    }

    pub(crate) const fn open_occurrences(&self) -> u64 {
        self.open_occurrences
    }

    fn incomplete(&self, occurrences: &Integer) -> Stop {
        Stop::ValueLimit {
            limit: LimitKind::LiveOccurrences,
            bound: self.limit,
            needed: live_need(self.live, occurrences),
        }
    }
}

/// The live count that adding `occurrences` to `live` would reach.
pub(crate) fn live_need(live: u64, occurrences: &Integer) -> Needed {
    occurrences
        .to_u64()
        .map_or(Needed::Unrepresentable, |occurrences| {
            Needed::from_size(u128::from(live) + u128::from(occurrences))
        })
}
