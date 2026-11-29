//! A made-up circuit board for the grid sheets: traces, pads, vias, chips and two-pad parts that
//! look busy and mean nothing (the owner, 2026-11-29: *"Can you make fake electronic circuits that
//! just looks buzy, but does not mean anything. Purely for aestethice. As faint as the grid."*).
//!
//! **A board that tiles**: it is laid out on `side` × `side` grid squares that wrap round, east to
//! west and north to south, so the tile drawn from it repeats without a seam. A node sits at each
//! square's centre, so a trace runs between the grid's lines and never along one. Its coordinates
//! are not wrapped: a trace may run past the edge, and the tile wraps it as it draws.
//!
//! The routing is a board's, not a drawing's: traces run straight or turn by 45°, never cross,
//! leave a chip's pins side by side and end on a pad, a via or a part's pad.

/// The eight directions, a quarter turn every two: east, south-east, south, … north-east.
pub(super) const DIRS: [[i32; 2]; 8] = [
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
    [-1, 0],
    [-1, -1],
    [0, -1],
    [1, -1],
];

/// How a trace ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// A round pad.
    Pad,
    /// A via: a ring.
    Via,
    /// On a chip's pin or a part's pad, which draw it.
    Pin,
}

/// A trace: where it turns, first to last, and how each end is finished.
pub(super) struct Trace {
    pub corners: Vec<[i32; 2]>,
    pub ends: [End; 2],
}

/// A chip: its body's corner nodes and its pins, each a node beside the body.
pub(super) struct Chip {
    pub min: [i32; 2],
    pub max: [i32; 2],
    pub pins: Vec<[i32; 2]>,
}

/// A two-pad part, a resistor's or a capacitor's footprint: its pads, a node between them.
pub(super) struct Part {
    pub pads: [[i32; 2]; 2],
}

#[derive(Default)]
pub(super) struct Board {
    pub traces: Vec<Trace>,
    pub chips: Vec<Chip>,
    pub parts: Vec<Part>,
}

/// SplitMix64: a board is the same on every machine and every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// `0..n`.
    fn below(&mut self, n: i32) -> i32 {
        (self.next() % n.max(1) as u64) as i32
    }

    fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }

    fn turn(&mut self) -> usize {
        if self.chance(0.5) { 1 } else { 7 }
    }
}

/// Whether `dir` is one of the four diagonals.
fn diagonal(dir: usize) -> bool {
    !dir.is_multiple_of(2)
}

fn step(p: [i32; 2], dir: usize) -> [i32; 2] {
    [p[0] + DIRS[dir][0], p[1] + DIRS[dir][1]]
}

/// Which nodes are taken, and which squares a diagonal already crosses, on the wrapping board.
pub(super) struct Space {
    side: i32,
    taken: Vec<bool>,
    crossed: Vec<bool>,
}

impl Space {
    pub(super) fn new(side: i32) -> Self {
        let size = (side * side) as usize;
        Self {
            side,
            taken: vec![false; size],
            crossed: vec![false; size],
        }
    }

    pub(super) fn index(&self, p: [i32; 2]) -> usize {
        (p[1].rem_euclid(self.side) * self.side + p[0].rem_euclid(self.side)) as usize
    }

    fn free(&self, p: [i32; 2]) -> bool {
        !self.taken[self.index(p)]
    }

    fn take(&mut self, p: [i32; 2]) {
        let index = self.index(p);
        self.taken[index] = true;
    }

    fn release(&mut self, p: [i32; 2]) {
        let index = self.index(p);
        self.taken[index] = false;
    }

    /// Every node from `min` to `max` free.
    fn clear(&self, min: [i32; 2], max: [i32; 2]) -> bool {
        (min[1]..=max[1]).all(|y| (min[0]..=max[0]).all(|x| self.free([x, y])))
    }

    /// The square a diagonal step from `from` in `dir` crosses.
    pub(super) fn square(&self, from: [i32; 2], dir: usize) -> usize {
        let to = step(from, dir);
        self.index([from[0].min(to[0]), from[1].min(to[1])])
    }

    /// Whether a step from `from` in `dir` may be taken: onto a free node, and, a diagonal, across
    /// a square no other diagonal crosses.
    fn open(&self, from: [i32; 2], dir: usize) -> bool {
        self.free(step(from, dir)) && (!diagonal(dir) || !self.crossed[self.square(from, dir)])
    }

    fn go(&mut self, path: &mut Vec<[i32; 2]>, dir: usize) {
        let at = path[path.len() - 1];
        if diagonal(dir) {
            let square = self.square(at, dir);
            self.crossed[square] = true;
        }
        let next = step(at, dir);
        self.take(next);
        path.push(next);
    }
}

/// A trace's route before it turns free: so many steps in each direction, in order.
type Plan = Vec<(usize, i32)>;

/// Runs a trace from `start` (taken by the caller) along `plan`, then `wander` steps more of its
/// own, turning by 45° now and then; it stops where the way is shut. Returns every node it took,
/// `start` first.
fn route(
    space: &mut Space,
    rng: &mut Rng,
    start: [i32; 2],
    plan: &Plan,
    wander: i32,
) -> Vec<[i32; 2]> {
    let mut path = vec![start];
    let mut dir = plan.first().map_or(0, |(d, _)| *d);
    for &(d, steps) in plan {
        dir = d;
        for _ in 0..steps {
            if !space.open(path[path.len() - 1], dir) {
                return path;
            }
            space.go(&mut path, dir);
        }
    }
    let mut run = 0;
    for _ in 0..wander {
        // Straight runs, a diagonal short: a board's routing, not a scribble.
        let turning = run >= 2 && rng.chance(if diagonal(dir) { 0.45 } else { 0.15 });
        let wanted = if turning { (dir + rng.turn()) % 8 } else { dir };
        let at = path[path.len() - 1];
        let Some(next) = [wanted, dir, (dir + 1) % 8, (dir + 7) % 8]
            .into_iter()
            .find(|d| space.open(at, *d))
        else {
            break;
        };
        run = if next == dir { run + 1 } else { 0 };
        dir = next;
        space.go(&mut path, dir);
    }
    path
}

/// Only the nodes where a path turns, and its two ends.
fn corners(path: &[[i32; 2]]) -> Vec<[i32; 2]> {
    let mut out = vec![path[0]];
    for window in path.windows(3) {
        let a = [window[1][0] - window[0][0], window[1][1] - window[0][1]];
        let b = [window[2][0] - window[1][0], window[2][1] - window[1][1]];
        if a != b {
            out.push(window[1]);
        }
    }
    if path.len() > 1 {
        out.push(path[path.len() - 1]);
    }
    out
}

fn finish(rng: &mut Rng) -> End {
    if rng.chance(0.6) { End::Pad } else { End::Via }
}

fn keep(board: &mut Board, path: &[[i32; 2]], ends: [End; 2]) {
    board.traces.push(Trace {
        corners: corners(path),
        ends,
    });
}

/// A board `side` squares across and down, the same for the same `side` every time.
pub(super) fn make(side: i32) -> Board {
    let mut rng = Rng(0x6D78_6D5F_7063_6221 ^ side as u64);
    let mut space = Space::new(side);
    let mut board = Board::default();
    let area = side * side;
    // Chips first: they need the most room.
    for _ in 0..area / 1100 {
        chip(&mut space, &mut rng, &mut board);
    }
    for _ in 0..area / 600 {
        part(&mut space, &mut rng, &mut board);
    }
    // Then the free traces, as many as find room.
    for _ in 0..area / 10 {
        let start = [rng.below(side), rng.below(side)];
        if !space.free(start) {
            continue;
        }
        space.take(start);
        let dir = if rng.chance(0.8) {
            2 * rng.below(4) as usize
        } else {
            1 + 2 * rng.below(4) as usize
        };
        let wander = 2 + rng.below(24);
        let path = route(&mut space, &mut rng, start, &vec![(dir, 1)], wander);
        if path.len() < 4 {
            for p in path {
                space.release(p);
            }
            continue;
        }
        let ends = [finish(&mut rng), finish(&mut rng)];
        keep(&mut board, &path, ends);
    }
    board
}

/// A chip somewhere free: a body with pins along its long sides, or all four, and a trace out of
/// each pin — a side's traces leaving together, turning together, then going their own ways.
fn chip(space: &mut Space, rng: &mut Rng, board: &mut Board) {
    let long = 4 + rng.below(7);
    let short = 2 + rng.below(4);
    let across = rng.chance(0.5);
    let size = if across { [long, short] } else { [short, long] };
    let min = [rng.below(space.side), rng.below(space.side)];
    let max = [min[0] + size[0] - 1, min[1] + size[1] - 1];
    if !space.clear([min[0] - 3, min[1] - 3], [max[0] + 3, max[1] + 3]) {
        return;
    }
    for y in min[1]..=max[1] {
        for x in min[0]..=max[0] {
            space.take([x, y]);
        }
    }
    let all_round = rng.chance(0.25);
    // Each side: the way out of it (east, south, west, north) and its pins.
    let mut sides: Vec<(usize, Vec<[i32; 2]>)> = Vec::new();
    if across || all_round {
        sides.push((6, (min[0]..=max[0]).map(|x| [x, min[1] - 1]).collect()));
        sides.push((2, (min[0]..=max[0]).map(|x| [x, max[1] + 1]).collect()));
    }
    if !across || all_round {
        sides.push((4, (min[1]..=max[1]).map(|y| [min[0] - 1, y]).collect()));
        sides.push((0, (min[1]..=max[1]).map(|y| [max[0] + 1, y]).collect()));
    }
    let mut pins = Vec::new();
    for (_, side) in &sides {
        for pin in side {
            space.take(*pin);
            pins.push(*pin);
        }
    }
    for (out, side) in sides {
        let turn = (out + rng.turn()) % 8;
        let plan: Plan = vec![
            (out, 1 + rng.below(3)),
            (turn, rng.below(5)),
            (out, 1 + rng.below(6)),
        ];
        // Every pin on a side follows one plan, so their traces run side by side and never meet.
        for pin in side {
            if rng.chance(0.15) {
                continue;
            }
            let wander = rng.below(14);
            let path = route(space, rng, pin, &plan, wander);
            if path.len() > 1 {
                let end = finish(rng);
                keep(board, &path, [End::Pin, end]);
            }
        }
    }
    board.chips.push(Chip { min, max, pins });
}

/// A two-pad part somewhere free, lying along a row or a column, and a trace out of each pad.
fn part(space: &mut Space, rng: &mut Rng, board: &mut Board) {
    let along = if rng.chance(0.5) { 0 } else { 2 };
    let a = [rng.below(space.side), rng.below(space.side)];
    let middle = step(a, along);
    let b = step(middle, along);
    if !space.clear([a[0] - 1, a[1] - 1], [b[0] + 1, b[1] + 1]) {
        return;
    }
    for p in [a, middle, b] {
        space.take(p);
    }
    for (pad, out) in [(a, (along + 4) % 8), (b, along)] {
        let plan = vec![(out, 1 + rng.below(3))];
        let wander = rng.below(12);
        let path = route(space, rng, pad, &plan, wander);
        if path.len() > 1 {
            let end = finish(rng);
            keep(board, &path, [End::Pin, end]);
        }
    }
    board.parts.push(Part { pads: [a, b] });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: i32 = 256;

    /// Every node a trace passes through, between and on its corners.
    fn nodes(trace: &Trace) -> Vec<[i32; 2]> {
        let mut out = vec![trace.corners[0]];
        for pair in trace.corners.windows(2) {
            let d = [
                (pair[1][0] - pair[0][0]).signum(),
                (pair[1][1] - pair[0][1]).signum(),
            ];
            let mut at = pair[0];
            while at != pair[1] {
                at = [at[0] + d[0], at[1] + d[1]];
                out.push(at);
            }
        }
        out
    }

    /// **Never touching, round the edges too**: no two traces share a node and no two diagonals
    /// cross a square, counted on the wrapping board.
    #[test]
    fn the_board_is_busy_and_its_traces_never_touch_one_another() {
        let board = make(SIDE);
        assert!(board.traces.len() > 1_000, "{} traces", board.traces.len());
        assert!(board.chips.len() > 10, "{} chips", board.chips.len());
        assert!(board.parts.len() > 20, "{} parts", board.parts.len());
        let space = Space::new(SIDE);
        let mut owner = vec![usize::MAX; (SIDE * SIDE) as usize];
        let mut crossed = vec![false; (SIDE * SIDE) as usize];
        for (index, trace) in board.traces.iter().enumerate() {
            let path = nodes(trace);
            for pair in path.windows(2) {
                let d = [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]];
                if d[0] != 0 && d[1] != 0 {
                    let dir = DIRS.iter().position(|v| *v == d).unwrap();
                    let square = space.square(pair[0], dir);
                    assert!(!crossed[square], "two diagonals cross at {pair:?}");
                    crossed[square] = true;
                }
            }
            for p in path {
                let slot = &mut owner[space.index(p)];
                assert!(*slot == usize::MAX, "traces {slot} and {index} share {p:?}");
                *slot = index;
            }
        }
    }

    #[test]
    fn a_trace_turns_by_45_degrees_never_more() {
        for trace in &make(SIDE).traces {
            for w in trace.corners.windows(3) {
                let a = [(w[1][0] - w[0][0]).signum(), (w[1][1] - w[0][1]).signum()];
                let b = [(w[2][0] - w[1][0]).signum(), (w[2][1] - w[1][1]).signum()];
                let turn = |v: [i32; 2]| DIRS.iter().position(|d| *d == v).unwrap();
                let by = (turn(b) + 8 - turn(a)) % 8;
                assert!(
                    by == 1 || by == 7,
                    "{:?} turns by {by} eighths",
                    trace.corners
                );
            }
        }
    }

    #[test]
    fn the_board_is_the_same_every_time() {
        let (a, b) = (make(SIDE), make(SIDE));
        assert_eq!(a.traces.len(), b.traces.len());
        assert!(
            a.traces
                .iter()
                .zip(&b.traces)
                .all(|(x, y)| x.corners == y.corners && x.ends == y.ends)
        );
    }
}
