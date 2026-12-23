use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::rules::TargetMode;
use crate::tetris::{spawn_piece, ActivePiece, Board, LockOutcome, COLS, TOTAL_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotDifficulty {
    Chill,
    Normal,
    Spicy,
}

impl Default for BotDifficulty {
    fn default() -> Self {
        BotDifficulty::Normal
    }
}

impl BotDifficulty {
    /// Interval between piece drops in milliseconds.
    pub fn move_interval_ms(self) -> u32 {
        match self {
            BotDifficulty::Chill => 1100,
            BotDifficulty::Normal => 650,
            BotDifficulty::Spicy => 360,
        }
    }

    pub fn mistake_rate(self) -> f32 {
        match self {
            BotDifficulty::Chill => 0.16,
            BotDifficulty::Normal => 0.05,
            BotDifficulty::Spicy => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BotBrain {
    pub difficulty: BotDifficulty,
    pub elapsed_ms: u32,
    pub target_rethink_ms: u32,
}

impl BotBrain {
    pub fn new(difficulty: BotDifficulty, offset_ms: u32) -> Self {
        Self {
            difficulty,
            elapsed_ms: offset_ms % difficulty.move_interval_ms(),
            target_rethink_ms: 0,
        }
    }

    /// Evaluates best placement (optionally swapping Hold piece) and executes it cleanly on `board`.
    pub fn play_best_move(&mut self, board: &mut Board, pending_garbage: u8) -> LockOutcome {
        let mut best_score = f32::NEG_INFINITY;
        let mut best_use_hold = false;
        let mut best_piece = board.active;

        let danger_mode = board.stack_height() >= 12 || pending_garbage >= 5;

        // Evaluate active piece placements
        self.evaluate_piece_options(
            board,
            board.active.kind,
            false,
            danger_mode,
            &mut best_score,
            &mut best_use_hold,
            &mut best_piece,
        );

        // Evaluate hold piece option
        if !board.hold_used {
            let hold_kind = board
                .hold
                .unwrap_or_else(|| board.bag.peek_n(1).into_iter().next().unwrap());
            self.evaluate_piece_options(
                board,
                hold_kind,
                true,
                danger_mode,
                &mut best_score,
                &mut best_use_hold,
                &mut best_piece,
            );
        }

        if best_use_hold {
            board.hold_piece();
        }
        board.active = best_piece;
        board.last_rotate = false;
        board.hard_drop_and_lock()
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_piece_options(
        &self,
        board: &Board,
        kind: crate::tetris::PieceKind,
        is_hold: bool,
        danger_mode: bool,
        best_score: &mut f32,
        best_use_hold: &mut bool,
        best_piece: &mut ActivePiece,
    ) {
        let spawn = spawn_piece(kind);
        let mut candidates: Vec<(ActivePiece, f32)> = Vec::with_capacity(40);

        for rot in 0..4u8 {
            for x in -3..=(COLS as i32 + 1) {
                let mut cand = ActivePiece {
                    kind,
                    x,
                    y: spawn.y,
                    rot,
                };
                if !board.fits(cand) {
                    // Try lowering slightly in case ceiling blocks spawn row
                    cand.y = 18;
                    if !board.fits(cand) {
                        continue;
                    }
                }
                let mut sim = board.clone();
                sim.active = cand;
                sim.last_rotate = false;
                while sim.move_by(0, -1) {}
                let landed = sim.active;
                let outcome = sim.lock_active();
                if outcome.topped_out {
                    continue;
                }
                let score = score_board(&sim, outcome.lines_cleared, danger_mode);
                candidates.push((landed, score));
            }
        }

        if candidates.is_empty() {
            return;
        }

        // Occasional imperfection for Chill / Normal bots so human party players can outplay them
        let noise = self.difficulty.mistake_rate();
        for (landed, mut score) in candidates {
            if noise > 0.0 {
                let mut rng = rand::thread_rng();
                score -= rng.gen_range(0.0..(noise * 12.0));
            }
            if score > *best_score {
                *best_score = score;
                *best_use_hold = is_hold;
                *best_piece = landed;
            }
        }
    }

    pub fn pick_target_mode(&mut self, pending_garbage: u8, attackers: usize) -> Option<TargetMode> {
        if attackers >= 2 || pending_garbage >= 5 {
            return Some(TargetMode::Attackers);
        }
        let mut rng = rand::thread_rng();
        let roll: f32 = rng.gen();
        Some(if roll < 0.40 {
            TargetMode::Kos
        } else if roll < 0.70 {
            TargetMode::Random
        } else if roll < 0.88 {
            TargetMode::Attackers
        } else {
            TargetMode::Badges
        })
    }
}

fn score_board(board: &Board, lines_cleared: u8, danger_mode: bool) -> f32 {
    let mut col_heights = [0usize; COLS];
    let mut holes = 0usize;

    for c in 0..COLS {
        let mut top = 0usize;
        for r in (0..TOTAL_ROWS).rev() {
            if board.cells[r][c] != 0 {
                top = r + 1;
                break;
            }
        }
        col_heights[c] = top;
        if top > 0 {
            for r in 0..(top - 1) {
                if board.cells[r][c] == 0 {
                    holes += 1;
                }
            }
        }
    }

    let agg_height: usize = col_heights.iter().sum();
    let max_height: usize = *col_heights.iter().max().unwrap_or(&0);
    let bumpiness: usize = col_heights
        .windows(2)
        .map(|w| w[0].abs_diff(w[1]))
        .sum();

    let clear_reward = match lines_cleared {
        0 => 0.0,
        1 => {
            if danger_mode {
                3.2
            } else {
                0.8
            }
        }
        2 => {
            if danger_mode {
                5.5
            } else {
                2.8
            }
        }
        3 => 6.0,
        4 => 12.5,
        _ => 12.5,
    };

    let height_weight = if danger_mode { 0.82 } else { 0.48 };
    let hole_weight = if danger_mode { 3.5 } else { 4.8 };

    clear_reward
        - (agg_height as f32) * height_weight
        - (max_height.saturating_sub(14) as f32) * 2.5
        - (holes as f32) * hole_weight
        - (bumpiness as f32) * 0.25
}
