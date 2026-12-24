//! Where a train or a standing cut lies: a run of track from its tail to its head.
use crate::network::{DirEdge, EPS, Network, UnitId};
use serde::{Deserialize, Serialize};

/// Part of an extent on one edge, as positions along the edge taken in the extent's
/// direction (tail towards head).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Piece {
    pub de: DirEdge,
    pub from: f64,
    pub to: f64,
}

/// A contiguous run of track, tail piece first, head piece last. Interior pieces cover
/// their whole edge.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Extent {
    pub pieces: Vec<Piece>,
}

impl Extent {
    pub fn length(&self) -> f64 {
        self.pieces.iter().map(|p| p.to - p.from).sum()
    }

    /// The same track seen from the other end.
    pub fn reversed(&self, net: &Network) -> Extent {
        Extent {
            pieces: self
                .pieces
                .iter()
                .rev()
                .map(|p| {
                    let len = net.length(p.de);
                    Piece {
                        de: p.de.reverse(),
                        from: len - p.to,
                        to: len - p.from,
                    }
                })
                .collect(),
        }
    }

    pub fn head(&self) -> Option<(DirEdge, f64)> {
        self.pieces.last().map(|p| (p.de, p.to))
    }

    pub fn tail(&self) -> Option<(DirEdge, f64)> {
        self.pieces.first().map(|p| (p.de, p.from))
    }

    /// The point `back` metres behind the head.
    pub fn point_behind_head(&self, mut back: f64) -> Option<(DirEdge, f64)> {
        for p in self.pieces.iter().rev() {
            let span = p.to - p.from;
            if back <= span + EPS {
                return Some((p.de, (p.to - back).max(p.from)));
            }
            back -= span;
        }
        None
    }

    /// Cuts the extent `back` metres behind the head: (front part, rear part).
    pub fn split(&self, back: f64) -> Option<(Extent, Extent)> {
        let total = self.length();
        if back <= EPS || back >= total - EPS {
            return None;
        }
        let mut front = Vec::new();
        let mut rear = Vec::new();
        let mut remaining = back;
        for p in self.pieces.iter().rev() {
            let span = p.to - p.from;
            if remaining <= EPS {
                rear.push(*p);
            } else if remaining >= span - EPS {
                front.push(*p);
                remaining -= span;
            } else {
                let cut = p.to - remaining;
                front.push(Piece { from: cut, ..*p });
                rear.push(Piece { to: cut, ..*p });
                remaining = 0.0;
            }
        }
        front.reverse();
        rear.reverse();
        Some((Extent { pieces: front }, Extent { pieces: rear }))
    }

    /// Joins `ahead` onto the head of this extent. The caller has checked they meet.
    pub fn join(&self, ahead: &Extent) -> Extent {
        let mut pieces = self.pieces.clone();
        for p in &ahead.pieces {
            match pieces.last_mut() {
                Some(last) if last.de == p.de && p.from <= last.to + EPS => {
                    last.to = last.to.max(p.to);
                }
                _ => pieces.push(*p),
            }
        }
        Extent { pieces }
    }

    /// Each piece as an edge and an offset interval, for overlap tests and drawing.
    pub fn intervals<'a>(
        &'a self,
        net: &'a Network,
    ) -> impl Iterator<Item = (crate::EdgeId, f64, f64)> + 'a {
        self.pieces.iter().map(move |p| {
            let e = net.edge(p.de.edge).expect("extents lie on live edges");
            let a = e.offset(p.de.dir, p.from);
            let b = e.offset(p.de.dir, p.to);
            (p.de.edge, a.min(b), a.max(b))
        })
    }

    /// Whether two extents share any length of track.
    pub fn overlaps(&self, other: &Extent, net: &Network) -> bool {
        self.intervals(net).any(|(e, a, b)| {
            other
                .intervals(net)
                .any(|(f, c, d)| e == f && a.max(c) < b.min(d) - 1e-6)
        })
    }

    /// Units the extent stands on, tail first: segments it covers and nodes it spans.
    pub(crate) fn units(&self, net: &Network, out: &mut Vec<UnitId>) {
        let mut buf = Vec::new();
        for (i, p) in self.pieces.iter().enumerate() {
            if i > 0 {
                let prev = self.pieces[i - 1].de;
                if let (Some(node), _) = net.next(prev) {
                    out.push(net.node(node).expect("live node").unit);
                }
            }
            let e = net.edge(p.de.edge).expect("live edge");
            let a = e.offset(p.de.dir, p.from);
            let b = e.offset(p.de.dir, p.to);
            buf.clear();
            e.segments_in(a.min(b), a.max(b), &mut buf);
            if p.de.dir == crate::Dir::Backward {
                buf.reverse();
            }
            out.extend(buf.iter().map(|s| s.0));
        }
    }

    /// The first point at or beyond `pos` along `de` where this extent lies, if it lies
    /// on that edge within `[pos, limit]`.
    pub(crate) fn first_point_on(&self, net: &Network, de: DirEdge, pos: f64, limit: f64) -> Option<f64> {
        let e = net.edge(de.edge)?;
        self.pieces
            .iter()
            .filter(|p| p.de.edge == de.edge)
            .filter_map(|p| {
                let a = e.offset(p.de.dir, p.from);
                let b = e.offset(p.de.dir, p.to);
                let (lo, hi) = (a.min(b), a.max(b));
                let pa = e.offset(de.dir, lo);
                let pb = e.offset(de.dir, hi);
                let (near, far) = (pa.min(pb), pa.max(pb));
                if far < pos - EPS || near > limit + EPS {
                    None
                } else {
                    Some(near.max(pos))
                }
            })
            .min_by(f64::total_cmp)
    }
}
