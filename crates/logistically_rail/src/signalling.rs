//! Signals the railway places itself, so that passing loops, sidings and junctions work
//! with no signalling by hand.
//!
//! **The rule.** Wherever two or more tracks meet on one side of a node (a switch), each
//! of those tracks gets a path signal facing the switch, `Rules::junction_signal_inset`
//! short of it. The single track on the other side of the switch gets none.
//!
//! **Standing clear.** Tracks leaving a switch run close together for some way, and a
//! train held at a signal there would stand foul of the track beside it. The railway
//! knows lengths, not shapes, so the game says how far along each track the tracks are
//! clear of each other ([`Railway::set_clearance`]) and the signal stands at least that
//! far back. Where that far has not been built yet the track gets no signal until it
//! has.
//!
//! **Why.** A train coming off a loop track, out of a siding or off a branch can then
//! stand clear of the switch until the line beyond is free, which is what lets two trains
//! pass at a loop. A train running along single track toward a switch has no signal to
//! stop at in front of it, so its reservation has to run through the switch to the next
//! place it may stand (the far end of a loop track, the end of a siding, its
//! destination). So it is only ever let onto a single line once it has somewhere to go at
//! the far end, and is never left standing on a single line in front of a loop it cannot
//! get into. A train too long for a loop track has no room to stand at its signal (the
//! interlocking only stops a train at a signal with room behind it clear of the last
//! switch) and is reserved through the loop instead.
//!
//! **Track opening piece by piece.** The rule looks only at each switch and its tracks,
//! so it can be run again after any change: a loop gets signals at one end when its
//! first piece opens (it is then a siding) and at the other when the last piece joins
//! up. A track that already has a signal facing the switch is left alone, so signals
//! survive later splits (which carry them along on the ground) and nothing is placed
//! twice. Signals go in under trains and standing wagons without disturbing them.
use crate::network::{Dir, EdgeId, End, Side, SignalId, SignalKind};
use crate::railway::{Aspect, RailError, Railway};
use crate::Signal;
use serde::{Deserialize, Serialize};

/// One signal as the game draws it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct SignalState {
    pub id: SignalId,
    pub edge: EdgeId,
    /// Metres from the edge's start end.
    pub offset: f64,
    /// Trains travelling this way along the edge obey it.
    pub facing: Dir,
    pub kind: SignalKind,
    /// Placed by the railway at a junction, rather than by hand.
    pub automatic: bool,
    pub aspect: Aspect,
}

impl Railway {
    /// Says that a train on `edge` must stand at least `metres` from the switch at its
    /// `end` to be clear of the other tracks that meet there. Junction signals placed
    /// from now on keep to it; those already standing are left where they are.
    pub fn set_clearance(&mut self, edge: EdgeId, end: End, metres: f64) {
        if metres.is_finite() && self.clearances.insert((edge, end), metres.max(0.0)) != Some(metres.max(0.0)) {
            // Look again at the junctions, even if no track has changed.
            self.signalled_revision = None;
        }
    }

    /// Places any junction signals still missing (see the module notes for the rule).
    /// Returns how many were placed. Cheap when nothing has changed since the last call.
    pub fn signal_junctions(&mut self) -> usize {
        if self.signalled_revision == Some(self.net.revision) {
            return 0;
        }
        let inset = self.rules.junction_signal_inset;
        let mut wanted: Vec<Signal> = Vec::new();
        for (_, node) in self.net.nodes() {
            for side in [Side::A, Side::B] {
                if !node.is_switch(side) {
                    continue;
                }
                for &(edge, end) in node.side(side) {
                    let clear = self.clearances.get(&(edge, end)).copied();
                    let back = clear.map_or(inset, |clear| clear.max(inset));
                    if let Some(signal) = self.junction_signal(edge, end, back, clear.is_some()) {
                        // A loop track whose two ends meet the same node would be listed
                        // twice.
                        if !wanted.contains(&signal) {
                            wanted.push(signal);
                        }
                    }
                }
            }
        }
        let mut placed = 0;
        for signal in wanted {
            match self.place_signal(signal, true) {
                Ok(_) => placed += 1,
                Err(RailError::Network(_)) => {}
                Err(e) => debug_assert!(false, "placing a junction signal: {e}"),
            }
        }
        self.signalled_revision = Some(self.net.revision);
        placed
    }

    /// The signal a track leaving a switch by `edge` (meeting it at `end`) should get,
    /// `inset` back along the track, or None if it has one already or is too short. The
    /// walk back passes plain joints, so that a track split between its signal and the
    /// switch still counts as signalled and a short first piece does not get one squeezed
    /// onto it. With `strict`, a track that does not yet reach `inset` from the switch
    /// gets nothing rather than a signal nearer than that.
    fn junction_signal(&self, edge: EdgeId, end: End, inset: f64, strict: bool) -> Option<Signal> {
        let (mut edge, mut end, mut back) = (edge, end, inset);
        for _ in 0..MAX_PIECES {
            let e = self.net.edge(edge)?;
            let len = e.length();
            // Travelling toward the switch along the edge.
            let facing = match end {
                End::End => Dir::Forward,
                End::Start => Dir::Backward,
            };
            if e.signals().iter().any(|s| self.net.signal(*s).is_some_and(|s| s.facing == facing)) {
                return None;
            }
            let at = |back: f64| {
                let offset = match facing {
                    Dir::Forward => len - back,
                    Dir::Backward => back,
                };
                Some(Signal { edge, offset, facing, kind: SignalKind::Path })
            };
            if len >= back + MIN_GAP {
                return at(back);
            }
            // The far end: carry on through a plain joint, otherwise settle for halfway.
            let (far, side) = match end {
                End::End => e.spec.from,
                End::Start => e.spec.to,
            };
            let node = self.net.node(far)?;
            let through = node.side(side).len() == 1 && node.side(side.other()).len() == 1;
            let next = node.side(side.other()).first().copied();
            match next {
                Some((n, n_end)) if through && n != edge => {
                    back -= len;
                    edge = n;
                    end = n_end;
                }
                _ if strict => return None,
                _ => return if len < 2.0 * MIN_GAP { None } else { at(back.min(len / 2.0)) },
            }
        }
        None
    }

    /// Every signal with where it stands and what it shows, for drawing.
    pub fn signal_states(&self) -> Vec<SignalState> {
        self.net
            .signals()
            .map(|(id, s)| SignalState {
                id,
                edge: s.edge,
                offset: s.offset,
                facing: s.facing,
                kind: s.kind,
                automatic: self.net.is_automatic(id),
                aspect: self.aspect(id).unwrap_or(Aspect::Danger),
            })
            .collect()
    }
}

/// Junction signals are not put on track shorter than twice this, metres.
const MIN_GAP: f64 = 1.0;
/// How many pieces of track the walk back from a switch passes before giving up.
const MAX_PIECES: usize = 64;
