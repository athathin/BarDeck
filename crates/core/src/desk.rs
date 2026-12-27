//! Where things on the desktop go. Pixels.

/// `left, top, right, bottom`.
pub type Area = (i32, i32, i32, i32);

/// So near an edge, and it jumps there.
pub const SNAP: i32 = 10;

/// All of it on the screen; its top left corner when it is bigger than that.
pub fn inside((x, y): (i32, i32), (w, h): (i32, i32), a: Area) -> (i32, i32) {
    (x.min(a.2 - w).max(a.0), y.min(a.3 - h).max(a.1))
}

/// Where something being dragged comes to lie: against the edges of the screen or of its neighbours, if one is near.
pub fn snap(at: (i32, i32), (w, h): (i32, i32), others: &[Area], a: Area) -> (i32, i32) {
    let near = |v: i32, list: &[i32]| list.iter().copied().min_by_key(|t| (t - v).abs()).filter(|t| (t - v).abs() <= SNAP).unwrap_or(v);
    let (mut xs, mut ys) = (vec![a.0, a.2 - w], vec![a.1, a.3 - h]);
    for o in others {
        // Only those it is next to: lined up with them, or against them.
        if at.1 < o.3 + SNAP && at.1 + h > o.1 - SNAP {
            xs.extend([o.0, o.2 - w, o.2, o.0 - w]);
        }
        if at.0 < o.2 + SNAP && at.0 + w > o.0 - SNAP {
            ys.extend([o.1, o.3 - h, o.3, o.1 - h]);
        }
    }
    inside((near(at.0, &xs), near(at.1, &ys)), (w, h), a)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Area = (0, 0, 1920, 1040);
    #[test]
    fn dragging_snaps_to_edges_and_neighbours() {
        assert_eq!(snap((1700, 6), (210, 70), &[], A), (1710, 0));
        assert_eq!(snap((900, 500), (210, 70), &[], A), (900, 500));
        let clock = (1710, 0, 1920, 70);
        assert_eq!(snap((1703, 77), (210, 100), &[clock], A), (1710, 70), "under it");
        assert_eq!(snap((1492, 3), (210, 100), &[clock], A), (1500, 0), "beside it");
        assert_eq!(snap((1492, 500), (210, 100), &[clock], A), (1492, 500), "far below it");
    }
    #[test]
    fn nothing_leaves_the_screen() {
        assert_eq!(snap((5000, -90), (210, 70), &[], A), (1710, 0));
        assert_eq!(inside((50, 50), (3000, 70), A), (0, 50));
    }
}
