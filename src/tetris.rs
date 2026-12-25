use rand::seq::SliceRandom;
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};

use crate::rules::ClearKind;

pub const COLS: usize = 10;
pub const VISIBLE_ROWS: usize = 20;
pub const TOTAL_ROWS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PieceKind {
    I = 1,
    O = 2,
    T = 3,
    S = 4,
    Z = 5,
    J = 6,
    L = 7,
}

impl PieceKind {
    pub const ALL: [PieceKind; 7] = [
        PieceKind::I,
        PieceKind::O,
        PieceKind::T,
        PieceKind::S,
        PieceKind::Z,
        PieceKind::J,
        PieceKind::L,
    ];

    pub fn color_id(self) -> u8 {
        self as u8
    }

    #[allow(dead_code)]
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(PieceKind::I),
            2 => Some(PieceKind::O),
            3 => Some(PieceKind::T),
            4 => Some(PieceKind::S),
            5 => Some(PieceKind::Z),
            6 => Some(PieceKind::J),
            7 => Some(PieceKind::L),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePiece {
    pub kind: PieceKind,
    pub x: i32,
    pub y: i32,
    pub rot: u8,
}

/// Cell offsets `(dx, dy)` where `+x` is right and `+y` is up.
pub fn piece_cells(kind: PieceKind, rot: u8) -> [(i32, i32); 4] {
    let r = rot % 4;
    match kind {
        PieceKind::O => [(0, 0), (1, 0), (0, 1), (1, 1)],
        PieceKind::I => match r {
            0 => [(0, 2), (1, 2), (2, 2), (3, 2)],
            1 => [(2, 0), (2, 1), (2, 2), (2, 3)],
            2 => [(0, 1), (1, 1), (2, 1), (3, 1)],
            _ => [(1, 0), (1, 1), (1, 2), (1, 3)],
        },
        _ => {
            let base = match kind {
                PieceKind::T => [(-1, 0), (0, 0), (1, 0), (0, 1)],
                PieceKind::J => [(-1, 1), (-1, 0), (0, 0), (1, 0)],
                PieceKind::L => [(1, 1), (-1, 0), (0, 0), (1, 0)],
                PieceKind::S => [(-1, 0), (0, 0), (0, 1), (1, 1)],
                PieceKind::Z => [(-1, 1), (0, 1), (0, 0), (1, 0)],
                PieceKind::I | PieceKind::O => unreachable!(),
            };
            base.map(|(x, y)| match r {
                0 => (x, y),
                1 => (y, -x),
                2 => (-x, -y),
                _ => (-y, x),
            })
        }
    }
}

#[allow(dead_code)]
pub fn wall_kicks(kind: PieceKind, from: u8, to: u8) -> [(i32, i32); 5] {
    let f = from % 4;
    let t = to % 4;
    match kind {
        PieceKind::O => [(0, 0); 5],
        PieceKind::I => match (f, t) {
            (0, 1) => [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)],
            (1, 0) => [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)],
            (1, 2) => [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)],
            (2, 1) => [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)],
            (2, 3) => [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)],
            (3, 2) => [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)],
            (3, 0) => [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)],
            (0, 3) => [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)],
            _ => [(0, 0); 5],
        },
        _ => match (f, t) {
            (0, 1) => [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)],
            (1, 0) => [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)],
            (1, 2) => [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)],
            (2, 1) => [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)],
            (2, 3) => [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)],
            (3, 2) => [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)],
            (3, 0) => [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)],
            (0, 3) => [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)],
            _ => [(0, 0); 5],
        },
    }
}

pub fn spawn_piece(kind: PieceKind) -> ActivePiece {
    match kind {
        PieceKind::I => ActivePiece {
            kind,
            x: 3,
            y: 18,
            rot: 0,
        },
        PieceKind::O => ActivePiece {
            kind,
            x: 4,
            y: 20,
            rot: 0,
        },
        _ => ActivePiece {
            kind,
            x: 4,
            y: 20,
            rot: 0,
        },
    }
}

#[derive(Debug, Clone)]
pub struct BagRng {
    rng: StdRng,
    queue: Vec<PieceKind>,
}

impl BagRng {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            rng: StdRng::seed_from_u64(seed),
            queue: Vec::with_capacity(14),
        };
        s.refill();
        s.refill();
        s
    }

    fn refill(&mut self) {
        let mut bag = PieceKind::ALL.to_vec();
        bag.shuffle(&mut self.rng);
        self.queue.extend(bag);
    }

    pub fn pop(&mut self) -> PieceKind {
        if self.queue.len() <= 7 {
            self.refill();
        }
        self.queue.remove(0)
    }

    pub fn peek_n(&self, n: usize) -> Vec<PieceKind> {
        self.queue.iter().copied().take(n).collect()
    }
}

#[derive(Debug, Clone)]
pub struct LockOutcome {
    pub clear_kind: ClearKind,
    pub lines_cleared: u8,
    pub perfect_clear: bool,
    pub topped_out: bool,
    pub was_b2b_before: bool,
    pub combo_at_clear: u32,
}

#[derive(Debug, Clone)]
pub struct Board {
    /// Bottom-up rows: `cells[0]` is bottom row, `cells[19]` is top visible row.
    pub cells: [[u8; COLS]; TOTAL_ROWS],
    pub active: ActivePiece,
    pub hold: Option<PieceKind>,
    pub hold_used: bool,
    pub bag: BagRng,
    pub b2b: bool,
    pub combo: Option<u32>,
    pub last_rotate: bool,
    pub last_kick_idx: u8,
    pub alive: bool,
    pub lines_cleared_total: u32,
}

impl Board {
    pub fn new(seed: u64) -> Self {
        let mut bag = BagRng::new(seed);
        let first = bag.pop();
        Self {
            cells: [[0; COLS]; TOTAL_ROWS],
            active: spawn_piece(first),
            hold: None,
            hold_used: false,
            bag,
            b2b: false,
            combo: None,
            last_rotate: false,
            last_kick_idx: 0,
            alive: true,
            lines_cleared_total: 0,
        }
    }

    pub fn fits(&self, piece: ActivePiece) -> bool {
        for (dx, dy) in piece_cells(piece.kind, piece.rot) {
            let x = piece.x + dx;
            let y = piece.y + dy;
            if x < 0 || x >= COLS as i32 || y < 0 || y >= TOTAL_ROWS as i32 {
                return false;
            }
            if self.cells[y as usize][x as usize] != 0 {
                return false;
            }
        }
        true
    }

    pub fn move_by(&mut self, dx: i32, dy: i32) -> bool {
        let mut next = self.active;
        next.x += dx;
        next.y += dy;
        if self.fits(next) {
            self.active = next;
            self.last_rotate = false;
            self.last_kick_idx = 0;
            true
        } else {
            false
        }
    }

    #[allow(dead_code)]
    pub fn rotate(&mut self, cw: bool) -> bool {
        let from = self.active.rot;
        let to = if cw { (from + 1) % 4 } else { (from + 3) % 4 };
        for (idx, (kx, ky)) in wall_kicks(self.active.kind, from, to).into_iter().enumerate() {
            let candidate = ActivePiece {
                kind: self.active.kind,
                x: self.active.x + kx,
                y: self.active.y + ky,
                rot: to,
            };
            if self.fits(candidate) {
                self.active = candidate;
                self.last_rotate = true;
                self.last_kick_idx = idx as u8;
                return true;
            }
        }
        false
    }

    pub fn hold_piece(&mut self) -> bool {
        if self.hold_used || !self.alive {
            return false;
        }
        let curr = self.active.kind;
        let next_kind = match self.hold {
            Some(h) => {
                self.hold = Some(curr);
                h
            }
            None => {
                self.hold = Some(curr);
                self.bag.pop()
            }
        };
        let spawned = spawn_piece(next_kind);
        self.hold_used = true;
        self.last_rotate = false;
        self.last_kick_idx = 0;
        if !self.fits(spawned) {
            self.alive = false;
            return false;
        }
        self.active = spawned;
        true
    }

    pub fn hard_drop_and_lock(&mut self) -> LockOutcome {
        while self.move_by(0, -1) {}
        self.lock_active()
    }

    fn detect_tspin(&self) -> (bool, bool) {
        if self.active.kind != PieceKind::T || !self.last_rotate {
            return (false, false);
        }
        let corners = [(-1, 1), (1, 1), (-1, -1), (1, -1)];
        let is_filled = |(dx, dy): (i32, i32)| -> bool {
            let x = self.active.x + dx;
            let y = self.active.y + dy;
            if x < 0 || x >= COLS as i32 || y < 0 || y >= TOTAL_ROWS as i32 {
                return true;
            }
            self.cells[y as usize][x as usize] != 0
        };
        let filled_count = corners.iter().filter(|&&c| is_filled(c)).count();
        if filled_count < 3 {
            return (false, false);
        }
        let front = match self.active.rot % 4 {
            0 => [(-1, 1), (1, 1)],
            1 => [(1, 1), (1, -1)],
            2 => [(-1, -1), (1, -1)],
            _ => [(-1, 1), (-1, -1)],
        };
        let front_filled = is_filled(front[0]) && is_filled(front[1]);
        let is_mini = !front_filled && self.last_kick_idx != 4;
        (true, is_mini)
    }

    pub fn lock_active(&mut self) -> LockOutcome {
        let color = self.active.kind.color_id();
        let (is_tspin, is_mini) = self.detect_tspin();
        let mut all_above_visible = true;

        for (dx, dy) in piece_cells(self.active.kind, self.active.rot) {
            let x = (self.active.x + dx) as usize;
            let y = (self.active.y + dy) as usize;
            if y < VISIBLE_ROWS {
                all_above_visible = false;
            }
            if y < TOTAL_ROWS && x < COLS {
                self.cells[y][x] = color;
            }
        }

        // Clear full rows
        let mut cleared = 0u8;
        let mut write_row = 0usize;
        for read_row in 0..TOTAL_ROWS {
            let full = self.cells[read_row].iter().all(|&c| c != 0);
            if full {
                cleared += 1;
            } else {
                if write_row != read_row {
                    self.cells[write_row] = self.cells[read_row];
                }
                write_row += 1;
            }
        }
        for r in write_row..TOTAL_ROWS {
            self.cells[r] = [0; COLS];
        }

        self.lines_cleared_total += u32::from(cleared);

        let clear_kind = match (is_tspin, is_mini, cleared) {
            (true, true, 1) => ClearKind::TSpinMiniSingle,
            (true, true, 2) => ClearKind::TSpinMiniDouble,
            (true, false, 1) => ClearKind::TSpinSingle,
            (true, false, 2) => ClearKind::TSpinDouble,
            (true, false, 3) => ClearKind::TSpinTriple,
            (_, _, 1) => ClearKind::Single,
            (_, _, 2) => ClearKind::Double,
            (_, _, 3) => ClearKind::Triple,
            (_, _, 4) => ClearKind::Tetris,
            _ => ClearKind::None,
        };

        let was_b2b_before = self.b2b;
        let mut combo_at_clear = 0;

        if cleared > 0 {
            let next_combo = match self.combo {
                None => 0,
                Some(c) => c + 1,
            };
            self.combo = Some(next_combo);
            combo_at_clear = next_combo;
            self.b2b = clear_kind.is_difficult();
        } else {
            self.combo = None;
        }

        let perfect_clear = cleared > 0
            && self
                .cells
                .iter()
                .all(|row| row.iter().all(|&c| c == 0));

        if all_above_visible {
            self.alive = false;
            return LockOutcome {
                clear_kind,
                lines_cleared: cleared,
                perfect_clear,
                topped_out: true,
                was_b2b_before,
                combo_at_clear,
            };
        }

        // Spawn next piece
        let next_kind = self.bag.pop();
        let next_piece = spawn_piece(next_kind);
        self.hold_used = false;
        self.last_rotate = false;
        self.last_kick_idx = 0;

        if !self.fits(next_piece) {
            self.alive = false;
            return LockOutcome {
                clear_kind,
                lines_cleared: cleared,
                perfect_clear,
                topped_out: true,
                was_b2b_before,
                combo_at_clear,
            };
        }

        self.active = next_piece;
        LockOutcome {
            clear_kind,
            lines_cleared: cleared,
            perfect_clear,
            topped_out: false,
            was_b2b_before,
            combo_at_clear,
        }
    }

    /// Inserts `lines` rows of clean garbage at the bottom with a shared hole column.
    /// Returns true if pushing rows up forces the board / active piece to top out.
    #[allow(dead_code)]
    pub fn insert_garbage(&mut self, lines: u8, hole_col: u8) -> bool {
        let holes = vec![hole_col % COLS as u8; usize::from(lines)];
        self.insert_garbage_rows(&holes)
    }

    /// Inserts `hole_cols.len()` rows of garbage at the bottom with per-row hole columns.
    /// Returns true if pushing rows up forces the board / active piece to top out.
    pub fn insert_garbage_rows(&mut self, hole_cols: &[u8]) -> bool {
        let n = hole_cols.len();
        if n == 0 || !self.alive {
            return false;
        }

        // Check if any existing blocks would overflow TOTAL_ROWS
        for r in (TOTAL_ROWS - n)..TOTAL_ROWS {
            if self.cells[r].iter().any(|&c| c != 0) {
                self.alive = false;
                return true;
            }
        }

        for r in (n..TOTAL_ROWS).rev() {
            self.cells[r] = self.cells[r - n];
        }
        for (r, &hc) in hole_cols.iter().enumerate() {
            let mut row = [8u8; COLS];
            row[usize::from(hc % COLS as u8)] = 0;
            self.cells[r] = row;
        }

        // Push active piece up if needed so it doesn't overlap freshly inserted garbage
        while !self.fits(self.active) {
            self.active.y += 1;
            if self.active.y >= (VISIBLE_ROWS + 6) as i32 {
                self.alive = false;
                return true;
            }
        }

        false
    }

    /// Highest occupied visible/buffer row + 1 (0..=20+)
    pub fn stack_height(&self) -> u8 {
        for r in (0..TOTAL_ROWS).rev() {
            if self.cells[r].iter().any(|&c| c != 0) {
                return (r + 1).min(20) as u8;
            }
        }
        0
    }

    /// Returns a 200-byte snapshot (top visible row 19 down to bottom row 0),
    /// compositing the active piece into the snapshot for TV spectator display.
    pub fn visible_snapshot_with_active(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(VISIBLE_ROWS * COLS);
        let active_cells = if self.alive {
            Some((
                self.active.kind.color_id(),
                piece_cells(self.active.kind, self.active.rot)
                    .map(|(dx, dy)| (self.active.x + dx, self.active.y + dy)),
            ))
        } else {
            None
        };

        for r in (0..VISIBLE_ROWS).rev() {
            for c in 0..COLS {
                let mut val = self.cells[r][c];
                if val == 0 {
                    if let Some((color, ac)) = active_cells {
                        if ac.iter().any(|&(ax, ay)| ax == c as i32 && ay == r as i32) {
                            val = color;
                        }
                    }
                }
                out.push(val);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_line_clear_and_perfect_clear() {
        let mut b = Board::new(42);
        // Fill bottom row except column 4, place O or I? Use I horizontal at row 0?
        // Easier: fill row 0 cols 0..6, drop I horizontally at x=6
        for c in 0..6 {
            b.cells[0][c] = 1;
        }
        b.active = ActivePiece {
            kind: PieceKind::I,
            x: 6,
            y: 2,
            rot: 0,
        };
        let outcome = b.hard_drop_and_lock();
        assert_eq!(outcome.lines_cleared, 1);
        assert_eq!(outcome.clear_kind, ClearKind::Single);
        assert!(outcome.perfect_clear);
        assert!(!outcome.topped_out);
    }

    #[test]
    fn test_tspin_double_detection() {
        let mut b = Board::new(7);
        // Build classic T-spin Double slot in rows 0 and 1 at cols 3..=5
        for r in 0..2 {
            for c in 0..COLS {
                b.cells[r][c] = 8;
            }
        }
        b.cells[1][3] = 0;
        b.cells[1][4] = 0;
        b.cells[1][5] = 0;
        b.cells[0][4] = 0;
        // Overhang at row 2 col 3 so 3 corners around (4, 1) are filled after rotation
        b.cells[2][3] = 8;

        // Start T rotated Left (3) at (4, 1) and rotate CCW -> 2 (pointing down)
        b.active = ActivePiece {
            kind: PieceKind::T,
            x: 4,
            y: 1,
            rot: 3,
        };
        assert!(b.rotate(false));
        assert_eq!(b.active.rot, 2);
        let outcome = b.lock_active();
        assert_eq!(outcome.clear_kind, ClearKind::TSpinDouble);
        assert_eq!(outcome.lines_cleared, 2);
    }

    #[test]
    fn test_garbage_insertion_pushes_stack_up() {
        let mut b = Board::new(11);
        b.cells[0][0] = 2;
        assert!(!b.insert_garbage(4, 5));
        assert_eq!(b.cells[4][0], 2);
        assert_eq!(b.cells[0][5], 0);
        assert_eq!(b.cells[0][0], 8);
    }
}
