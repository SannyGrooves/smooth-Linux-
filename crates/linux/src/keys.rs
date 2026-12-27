//! Moving about in a panel with the keyboard.
use crate::ui::Spot;
use smooth_core::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// The place next to `from` in this direction, or the first one when there is none yet.
pub fn nearest(spots: &[Spot], from: Option<usize>, dir: Dir) -> Option<usize> {
    let seen = |s: &Spot| s.r.w > 1.0 && s.r.h > 1.0;
    let Some(at) = from.and_then(|i| spots.get(i)).filter(|s| seen(s)).map(|s| s.r) else { return spots.iter().position(seen) };
    let mut best: Option<(f32, usize)> = None;
    for (i, s) in spots.iter().enumerate().filter(|(i, s)| Some(*i) != from && seen(s)) {
        let far = distance(at, s.r, dir);
        if let Some(d) = far.filter(|d| best.is_none_or(|b| *d < b.0)) {
            best = Some((d, i));
        }
    }
    best.map(|b| b.1)
}
/// How far `b` is from `a`, or `None` if it is not in this direction. Off to the side counts for more than far away.
fn distance(a: Rect, b: Rect, dir: Dir) -> Option<f32> {
    let (ahead, start, end, from, to) = match dir {
        Dir::Up => (a.cy() - b.cy(), a.x, a.right(), b.x, b.right()),
        Dir::Down => (b.cy() - a.cy(), a.x, a.right(), b.x, b.right()),
        Dir::Left => (a.cx() - b.cx(), a.y, a.bottom(), b.y, b.bottom()),
        Dir::Right => (b.cx() - a.cx(), a.y, a.bottom(), b.y, b.bottom()),
    };
    let beside = (from - end).max(start - to).max(0.0);
    let middle = ((start + end) - (from + to)).abs() * 0.05;
    // A button inside a line shares its middle with it, and is still reached to the side.
    (ahead > 2.0 && !(matches!(dir, Dir::Left | Dir::Right) && beside > 0.0)).then_some(ahead + beside * 3.0 + middle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Act;
    use smooth_core::rect;

    #[test]
    fn arrows_find_their_way() {
        // A field over two rows of three, the last one cut off.
        let at = [
            rect(0.0, 0.0, 300.0, 40.0),
            rect(0.0, 50.0, 90.0, 90.0),
            rect(100.0, 50.0, 90.0, 90.0),
            rect(200.0, 50.0, 90.0, 90.0),
            rect(0.0, 150.0, 90.0, 90.0),
            rect(100.0, 150.0, 90.0, 90.0),
            rect(200.0, 150.0, 90.0, 0.0),
        ];
        let spots: Vec<Spot> = at.iter().map(|r| Spot { r: *r, radius: 0.0, label: String::new(), act: Act::None, alt: Act::None }).collect();
        let go = |i, d| nearest(&spots, Some(i), d);
        assert_eq!(nearest(&spots, None, Dir::Down), Some(0));
        assert_eq!((go(0, Dir::Down), go(1, Dir::Right), go(2, Dir::Down), go(5, Dir::Up), go(4, Dir::Up)), (Some(2), Some(2), Some(5), Some(2), Some(1)));
        assert_eq!((go(3, Dir::Right), go(5, Dir::Right), go(5, Dir::Down), go(1, Dir::Up)), (None, None, None, Some(0)));
    }
}
