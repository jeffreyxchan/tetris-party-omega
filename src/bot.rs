use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::rules::TargetMode;
use crate::tetris::{spawn_piece, ActivePiece, Board, LockOutcome, COLS, TOTAL_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotDifficulty {
    Beginner,
    Chill,
    Normal,
    Hard,
    Spicy,
    SuperSpicy,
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
            BotDifficulty::Beginner => 1600,
            BotDifficulty::Chill => 1250,
            BotDifficulty::Normal => 950,
            BotDifficulty::Hard => 650,
            BotDifficulty::Spicy => 380,
            BotDifficulty::SuperSpicy => 240,
        }
    }

    /// Probability of evaluating the Hold piece on a given turn.
    pub fn hold_use_chance(self) -> f32 {
        match self {
            BotDifficulty::Beginner => 0.0,
            BotDifficulty::Chill => 0.0,
            BotDifficulty::Normal => 0.45,
            BotDifficulty::Hard => 0.90,
            BotDifficulty::Spicy => 1.0,
            BotDifficulty::SuperSpicy => 1.0,
        }
    }

    /// Maximum random score noise subtracted from each candidate placement.
    /// Since creating a hole costs -4.8 in `score_board`, values >= 3.5 allow occasional real slips.
    pub fn score_noise(self) -> f32 {
        match self {
            BotDifficulty::Beginner => 9.5,
            BotDifficulty::Chill => 6.2,
            BotDifficulty::Normal => 3.8,
            BotDifficulty::Hard => 0.8,
            BotDifficulty::Spicy => 0.0,
            BotDifficulty::SuperSpicy => 0.0,
        }
    }

    /// Chance to pick a suboptimal runner-up placement (simulating human misdrops).
    pub fn blunder_chance(self) -> f32 {
        match self {
            BotDifficulty::Beginner => 0.28,
            BotDifficulty::Chill => 0.15,
            BotDifficulty::Normal => 0.07,
            BotDifficulty::Hard => 0.0,
            BotDifficulty::Spicy => 0.0,
            BotDifficulty::SuperSpicy => 0.0,
        }
    }

    pub fn values_combos(self) -> bool {
        matches!(self, BotDifficulty::Spicy | BotDifficulty::SuperSpicy)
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

    /// Evaluates placements (optionally swapping Hold piece) and executes the chosen move on `board`.
    pub fn play_best_move(&mut self, board: &mut Board, pending_garbage: u8) -> LockOutcome {
        let mut rng = rand::thread_rng();
        let danger_mode = board.stack_height() >= 12 || pending_garbage >= 5;
        let combo_active = board.combo.is_some();
        let values_combos = self.difficulty.values_combos();
        let mut all_candidates: Vec<(ActivePiece, bool, f32)> = Vec::with_capacity(80);

        // Evaluate active piece placements
        self.collect_piece_options(
            board,
            board.active.kind,
            false,
            danger_mode,
            combo_active,
            values_combos,
            &mut rng,
            &mut all_candidates,
        );

        // Evaluate hold piece option according to difficulty
        let hold_chance = self.difficulty.hold_use_chance();
        let consider_hold = !board.hold_used
            && (hold_chance >= 1.0 || (hold_chance > 0.0 && rng.gen::<f32>() < hold_chance));
        if consider_hold {
            let hold_kind = board
                .hold
                .unwrap_or_else(|| board.bag.peek_n(1).into_iter().next().unwrap());
            self.collect_piece_options(
                board,
                hold_kind,
                true,
                danger_mode,
                combo_active,
                values_combos,
                &mut rng,
                &mut all_candidates,
            );
        }

        if let Some((best_piece, best_use_hold)) = self.choose_candidate(&mut all_candidates, &mut rng) {
            if best_use_hold {
                board.hold_piece();
            }
            board.active = best_piece;
            board.last_rotate = false;
        }
        board.hard_drop_and_lock()
    }

    fn choose_candidate(
        &self,
        candidates: &mut [(ActivePiece, bool, f32)],
        rng: &mut impl Rng,
    ) -> Option<(ActivePiece, bool)> {
        if candidates.is_empty() {
            return None;
        }
        candidates.sort_by(|a, b| b.2.total_cmp(&a.2));

        let blunder = self.difficulty.blunder_chance();
        let pick_idx = if blunder > 0.0 && candidates.len() > 1 && rng.gen::<f32>() < blunder {
            let max_alt = candidates.len().min(5);
            rng.gen_range(1..max_alt)
        } else {
            0
        };

        let (piece, use_hold, _) = candidates[pick_idx];
        Some((piece, use_hold))
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_piece_options(
        &self,
        board: &Board,
        kind: crate::tetris::PieceKind,
        is_hold: bool,
        danger_mode: bool,
        combo_active: bool,
        values_combos: bool,
        rng: &mut impl Rng,
        out: &mut Vec<(ActivePiece, bool, f32)>,
    ) {
        let spawn = spawn_piece(kind);
        let noise = self.difficulty.score_noise();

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
                let mut score = score_board(
                    &sim,
                    outcome.lines_cleared,
                    danger_mode,
                    combo_active && values_combos,
                );
                if noise > 0.0 {
                    score -= rng.gen_range(0.0..noise);
                }
                out.push((landed, is_hold, score));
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

fn score_board(board: &Board, lines_cleared: u8, danger_mode: bool, combo_bonus_active: bool) -> f32 {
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

    let mut clear_reward = match lines_cleared {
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

    if combo_bonus_active && lines_cleared > 0 {
        clear_reward += 2.4;
    }

    let height_weight = if danger_mode { 0.82 } else { 0.48 };
    let hole_weight = if danger_mode { 3.5 } else { 4.8 };

    clear_reward
        - (agg_height as f32) * height_weight
        - (max_height.saturating_sub(14) as f32) * 2.5
        - (holes as f32) * hole_weight
        - (bumpiness as f32) * 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bot_difficulty_progression_is_strictly_faster() {
        let tiers = [
            BotDifficulty::Beginner,
            BotDifficulty::Chill,
            BotDifficulty::Normal,
            BotDifficulty::Hard,
            BotDifficulty::Spicy,
            BotDifficulty::SuperSpicy,
        ];
        for pair in tiers.windows(2) {
            assert!(pair[0].move_interval_ms() > pair[1].move_interval_ms());
            assert!(pair[0].score_noise() >= pair[1].score_noise());
        }
    }
}
