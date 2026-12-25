use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const MAX_PENDING_GARBAGE: u8 = 12;
pub const MAX_PENDING_GARBAGE_PPT2: u8 = 20;
pub const MAX_ATTACK_PER_CLEAR: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSet {
    Ppt2,
    Tetris99,
}

impl Default for RuleSet {
    fn default() -> Self {
        RuleSet::Ppt2
    }
}

impl RuleSet {
    pub fn max_pending_garbage(self) -> u8 {
        match self {
            RuleSet::Ppt2 => MAX_PENDING_GARBAGE_PPT2,
            RuleSet::Tetris99 => MAX_PENDING_GARBAGE,
        }
    }

    pub fn uses_badges(self) -> bool {
        matches!(self, RuleSet::Tetris99)
    }

    pub fn blocks_garbage_during_combo(self) -> bool {
        matches!(self, RuleSet::Tetris99)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClearKind {
    None,
    Single,
    Double,
    Triple,
    Tetris,
    TSpinMiniSingle,
    TSpinMiniDouble,
    TSpinSingle,
    TSpinDouble,
    TSpinTriple,
}

#[allow(dead_code)]
impl ClearKind {
    pub fn lines_cleared(self) -> u8 {
        match self {
            ClearKind::None => 0,
            ClearKind::Single | ClearKind::TSpinMiniSingle | ClearKind::TSpinSingle => 1,
            ClearKind::Double | ClearKind::TSpinMiniDouble | ClearKind::TSpinDouble => 2,
            ClearKind::Triple | ClearKind::TSpinTriple => 3,
            ClearKind::Tetris => 4,
        }
    }

    pub fn base_sent(self) -> u32 {
        match self {
            ClearKind::None | ClearKind::Single | ClearKind::TSpinMiniSingle => 0,
            ClearKind::Double | ClearKind::TSpinMiniDouble => 1,
            ClearKind::Triple | ClearKind::TSpinSingle => 2,
            ClearKind::Tetris | ClearKind::TSpinDouble => 4,
            ClearKind::TSpinTriple => 6,
        }
    }

    pub fn is_difficult(self) -> bool {
        matches!(
            self,
            ClearKind::Tetris
                | ClearKind::TSpinMiniSingle
                | ClearKind::TSpinMiniDouble
                | ClearKind::TSpinSingle
                | ClearKind::TSpinDouble
                | ClearKind::TSpinTriple
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            ClearKind::None => "",
            ClearKind::Single => "SINGLE",
            ClearKind::Double => "DOUBLE",
            ClearKind::Triple => "TRIPLE",
            ClearKind::Tetris => "TETRIS",
            ClearKind::TSpinMiniSingle => "MINI T-SPIN",
            ClearKind::TSpinMiniDouble => "MINI T-SPIN DOUBLE",
            ClearKind::TSpinSingle => "T-SPIN SINGLE",
            ClearKind::TSpinDouble => "T-SPIN DOUBLE",
            ClearKind::TSpinTriple => "T-SPIN TRIPLE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetMode {
    Random,
    Attackers,
    Kos,
    Badges,
    Manual,
}

impl Default for TargetMode {
    fn default() -> Self {
        TargetMode::Random
    }
}

/// Exact Tetris 99 combo bonus table.
/// `combo` is 0 on the first clear, 1 on the second consecutive clear, etc.
#[allow(dead_code)]
pub fn combo_bonus(combo: u32) -> u32 {
    combo_bonus_for(RuleSet::Tetris99, combo)
}

/// Ruleset-aware combo bonus table.
/// - Tetris 99: 0, +1, +1, +2, +2, +3, +3, +4, +4, +4, +5...
/// - Puyo Puyo Tetris 2 (Tetris vs Tetris / TOJ): 0, +0, +1, +1, +2, +2, +3, +3, +4, +4, +4, +5...
pub fn combo_bonus_for(ruleset: RuleSet, combo: u32) -> u32 {
    match ruleset {
        RuleSet::Ppt2 => match combo {
            0 | 1 => 0,
            2 | 3 => 1,
            4 | 5 => 2,
            6 | 7 => 3,
            8..=10 => 4,
            _ => 5,
        },
        RuleSet::Tetris99 => match combo {
            0 => 0,
            1 | 2 => 1,
            3 | 4 => 2,
            5 | 6 => 3,
            7..=9 => 4,
            _ => 5,
        },
    }
}

/// Exact Tetris 99 multiple-attackers bonus table.
/// Applied whenever `lines_cleared > 0` and 2+ living opponents target this player.
pub fn multi_attacker_bonus(attacker_count: usize) -> u32 {
    match attacker_count {
        0 | 1 => 0,
        2 => 1,
        3 => 3,
        4 => 5,
        5 => 7,
        _ => 9,
    }
}

/// Badge pack tier (0..=4) from accumulated badge bits.
/// Pack thresholds: 2 (+25%), 6 (+50%), 14 (+75%), 30 (+100%).
pub fn badge_tier(badge_bits: u32) -> u8 {
    match badge_bits {
        0..=1 => 0,
        2..=5 => 1,
        6..=13 => 2,
        14..=29 => 3,
        _ => 4,
    }
}

/// Exact Tetris 99 badge attack boost percentage.
pub fn badge_boost_percent(badge_bits: u32) -> u32 {
    u32::from(badge_tier(badge_bits)) * 25
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackBreakdown {
    pub base: u32,
    pub b2b: u32,
    pub combo: u32,
    pub perfect_clear: u32,
    pub multi_attacker: u32,
    pub badge_boost_pct: u32,
    pub total_attack: u8,
}

/// Calculates total outgoing attack lines using the exact Tetris 99 formula.
#[allow(dead_code)]
pub fn calculate_attack(
    clear: ClearKind,
    was_b2b: bool,
    combo: u32,
    perfect_clear: bool,
    attacker_count: usize,
    badge_bits: u32,
) -> AttackBreakdown {
    calculate_attack_with_rules(
        RuleSet::Tetris99,
        clear,
        was_b2b,
        combo,
        perfect_clear,
        attacker_count,
        badge_bits,
    )
}

/// Calculates total outgoing attack lines for the active ruleset:
/// - `RuleSet::Ppt2`:
///   - Single sends 0 (unless combo >= 2 or Perfect Clear)
///   - Double 1, Triple 2, Tetris 4, T-Spin S/D/T 2/4/6, Mini T-Spin S/D 0/1, B2B +1
///   - PPT2/TOJ combo table (starts +1 at 2-combo / 3rd consecutive clear, up to +5)
///   - Perfect Clear sends a flat 10 lines (no extra clear/combo bonus stacked)
///   - No multi-attacker bonus and no KO badge multipliers
/// - `RuleSet::Tetris99`:
///   - raw = base + b2b + combo + perfect_clear(4) + multi_attacker
///   - boosted = floor(raw * (100 + badge_boost_pct) / 100), capped at 20
pub fn calculate_attack_with_rules(
    ruleset: RuleSet,
    clear: ClearKind,
    was_b2b: bool,
    combo: u32,
    perfect_clear: bool,
    attacker_count: usize,
    badge_bits: u32,
) -> AttackBreakdown {
    if clear == ClearKind::None {
        return AttackBreakdown {
            base: 0,
            b2b: 0,
            combo: 0,
            perfect_clear: 0,
            multi_attacker: 0,
            badge_boost_pct: if ruleset.uses_badges() {
                badge_boost_percent(badge_bits)
            } else {
                0
            },
            total_attack: 0,
        };
    }

    match ruleset {
        RuleSet::Ppt2 => {
            if perfect_clear {
                return AttackBreakdown {
                    base: 0,
                    b2b: 0,
                    combo: 0,
                    perfect_clear: 10,
                    multi_attacker: 0,
                    badge_boost_pct: 0,
                    total_attack: 10,
                };
            }
            let base = clear.base_sent();
            let b2b = if was_b2b && clear.is_difficult() { 1 } else { 0 };
            let combo_pts = combo_bonus_for(RuleSet::Ppt2, combo);
            let total = (base + b2b + combo_pts).min(MAX_ATTACK_PER_CLEAR) as u8;
            AttackBreakdown {
                base,
                b2b,
                combo: combo_pts,
                perfect_clear: 0,
                multi_attacker: 0,
                badge_boost_pct: 0,
                total_attack: total,
            }
        }
        RuleSet::Tetris99 => {
            let base = clear.base_sent();
            let b2b = if was_b2b && clear.is_difficult() { 1 } else { 0 };
            let combo_pts = combo_bonus_for(RuleSet::Tetris99, combo);
            let pc = if perfect_clear { 4 } else { 0 };
            let multi = multi_attacker_bonus(attacker_count);
            let raw = base + b2b + combo_pts + pc + multi;

            let boost_pct = badge_boost_percent(badge_bits);
            let boosted = (raw * (100 + boost_pct)) / 100;
            let total = boosted.min(MAX_ATTACK_PER_CLEAR) as u8;

            AttackBreakdown {
                base,
                b2b,
                combo: combo_pts,
                perfect_clear: pc,
                multi_attacker: multi,
                badge_boost_pct: boost_pct,
                total_attack: total,
            }
        }
    }
}

/// Phase duration in milliseconds for each step of the 3-stage garbage fuse
/// (Yellow -> Red -> Flashing -> Ready).
/// Exact Tetris 99 timings: 2500ms (>50 alive), 1500ms (11..=50 alive), 500ms (<=10 alive).
/// PPT2 uses a faster 350ms-per-step (~1.05s total) warning fuse.
pub fn garbage_phase_duration_ms_for(ruleset: RuleSet, alive_count: usize) -> u32 {
    match ruleset {
        RuleSet::Ppt2 => 350,
        RuleSet::Tetris99 => {
            if alive_count <= 10 {
                500
            } else if alive_count <= 50 {
                1500
            } else {
                2500
            }
        }
    }
}

#[allow(dead_code)]
pub fn garbage_phase_duration_ms(alive_count: usize) -> u32 {
    garbage_phase_duration_ms_for(RuleSet::Tetris99, alive_count)
}

/// Gravity level (1..=11) from match elapsed seconds:
/// Advances 1 level every 45 seconds for a gradual, party-friendly ramp.
pub fn gravity_level(elapsed_secs: u64) -> u8 {
    let lvl = 1 + (elapsed_secs / 45);
    lvl.clamp(1, 11) as u8
}

/// Frames per row at 60 FPS for levels 1..=11 (gradual ramp suited for mobile & party play).
pub fn gravity_frames_per_row(level: u8) -> u32 {
    match level {
        1 => 60,
        2 => 54,
        3 => 46,
        4 => 38,
        5 => 30,
        6 => 24,
        7 => 18,
        8 => 13,
        9 => 9,
        10 => 6,
        _ => 3,
    }
}

#[allow(dead_code)]
pub fn soft_drop_frames_per_row(level: u8) -> u32 {
    match level {
        1 | 2 => 3,
        3 | 4 => 2,
        _ => 1,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GarbageStage {
    Queued,
    Yellow,
    Red,
    Flashing,
    Ready,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GarbageChunk {
    pub id: u64,
    pub attacker_id: String,
    pub lines: u8,
    pub hole_col: u8,
    #[serde(default)]
    pub hole_cols: Vec<u8>,
    pub stage: GarbageStage,
    pub stage_elapsed_ms: u32,
}

#[derive(Debug, Clone, Default)]
pub struct GarbageQueue {
    pub chunks: VecDeque<GarbageChunk>,
    next_chunk_id: u64,
}

impl GarbageQueue {
    pub fn total_lines(&self) -> u8 {
        self.chunks
            .iter()
            .map(|c| u16::from(c.lines))
            .sum::<u16>()
            .min(u16::from(MAX_PENDING_GARBAGE_PPT2)) as u8
    }

    /// Adds incoming garbage capped at 12 pending lines total (Tetris 99 default).
    #[allow(dead_code)]
    pub fn enqueue(&mut self, attacker_id: String, lines: u8, hole_col: u8) -> u8 {
        let holes = vec![hole_col % 10; usize::from(lines)];
        self.enqueue_with_rules(attacker_id, holes, RuleSet::Tetris99)
    }

    /// Adds incoming garbage with per-row hole columns capped according to the active ruleset.
    pub fn enqueue_with_rules(
        &mut self,
        attacker_id: String,
        hole_cols: Vec<u8>,
        ruleset: RuleSet,
    ) -> u8 {
        let lines = hole_cols.len().min(usize::from(u8::MAX)) as u8;
        if lines == 0 {
            return 0;
        }
        let max_pending = ruleset.max_pending_garbage();
        let current = self.total_lines();
        let room = max_pending.saturating_sub(current);
        let accepted = lines.min(room);
        if accepted == 0 {
            return 0;
        }
        let mut accepted_holes: Vec<u8> = hole_cols
            .into_iter()
            .take(usize::from(accepted))
            .map(|c| c % 10)
            .collect();
        let first_hole = accepted_holes.first().copied().unwrap_or(0);
        if accepted_holes.is_empty() {
            accepted_holes.push(first_hole);
        }
        self.next_chunk_id += 1;
        let stage = if self.chunks.is_empty() {
            GarbageStage::Yellow
        } else {
            GarbageStage::Queued
        };
        self.chunks.push_back(GarbageChunk {
            id: self.next_chunk_id,
            attacker_id,
            lines: accepted,
            hole_col: first_hole,
            hole_cols: accepted_holes,
            stage,
            stage_elapsed_ms: 0,
        });
        accepted
    }

    /// Advances only the front chunk's 3-step insertion timer (Tetris 99 default).
    #[allow(dead_code)]
    pub fn tick(&mut self, dt_ms: u32, alive_count: usize) {
        self.tick_with_rules(dt_ms, alive_count, RuleSet::Tetris99);
    }

    /// Advances only the front chunk's 3-step insertion timer using ruleset timings.
    pub fn tick_with_rules(&mut self, dt_ms: u32, alive_count: usize, ruleset: RuleSet) {
        let Some(front) = self.chunks.front_mut() else {
            return;
        };
        if front.stage == GarbageStage::Queued {
            front.stage = GarbageStage::Yellow;
            front.stage_elapsed_ms = 0;
        }
        if front.stage == GarbageStage::Ready {
            return;
        }

        let step_ms = garbage_phase_duration_ms_for(ruleset, alive_count);
        front.stage_elapsed_ms = front.stage_elapsed_ms.saturating_add(dt_ms);

        while front.stage_elapsed_ms >= step_ms && front.stage != GarbageStage::Ready {
            front.stage_elapsed_ms -= step_ms;
            front.stage = match front.stage {
                GarbageStage::Queued | GarbageStage::Yellow => GarbageStage::Red,
                GarbageStage::Red => GarbageStage::Flashing,
                GarbageStage::Flashing => GarbageStage::Ready,
                GarbageStage::Ready => GarbageStage::Ready,
            };
        }
    }

    /// Cancels incoming garbage from the front of the queue FIFO.
    /// Returns `(canceled_lines, leftover_outgoing_lines)`.
    pub fn cancel(&mut self, attack_lines: u8) -> (u8, u8) {
        let mut remaining = attack_lines;
        let mut canceled = 0u8;

        while remaining > 0 {
            let Some(front) = self.chunks.front_mut() else {
                break;
            };
            if front.lines <= remaining {
                remaining -= front.lines;
                canceled += front.lines;
                self.chunks.pop_front();
            } else {
                let trim = usize::from(remaining);
                front.lines -= remaining;
                if front.hole_cols.len() > trim {
                    front.hole_cols.drain(0..trim);
                    if let Some(&h) = front.hole_cols.first() {
                        front.hole_col = h;
                    }
                }
                canceled += remaining;
                remaining = 0;
            }
        }

        if let Some(front) = self.chunks.front_mut() {
            if front.stage == GarbageStage::Queued {
                front.stage = GarbageStage::Yellow;
                front.stage_elapsed_ms = 0;
            }
        }

        (canceled, remaining)
    }

    /// Pops at most one ready attack chunk when garbage is due to be inserted.
    pub fn pop_ready_attack(&mut self) -> Option<GarbageChunk> {
        let is_ready = self
            .chunks
            .front()
            .is_some_and(|c| c.stage == GarbageStage::Ready);
        if !is_ready {
            return None;
        }
        let popped = self.chunks.pop_front();
        if let Some(next_front) = self.chunks.front_mut() {
            if next_front.stage == GarbageStage::Queued {
                next_front.stage = GarbageStage::Yellow;
                next_front.stage_elapsed_ms = 0;
            }
        }
        popped
    }

    pub fn front_attacker(&self) -> Option<&str> {
        self.chunks.front().map(|c| c.attacker_id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exact_tetris99_attack_table() {
        // Single without combo/attackers sends 0
        let s = calculate_attack(ClearKind::Single, false, 0, false, 0, 0);
        assert_eq!(s.total_attack, 0);

        // B2B Tetris with 0 badges and 0 attackers: 4 + 1 = 5
        let t = calculate_attack(ClearKind::Tetris, true, 0, false, 1, 0);
        assert_eq!(t.total_attack, 5);

        // T-Spin Double with 1-combo (base 4 + combo 1 = 5)
        let tsd = calculate_attack(ClearKind::TSpinDouble, false, 1, false, 0, 0);
        assert_eq!(tsd.total_attack, 5);

        // KO bait example from wiki: Single + 6 attackers (+9) + 25% badge (2 bits) = floor(9 * 1.25) = 11
        let bait = calculate_attack(ClearKind::Single, false, 0, false, 6, 2);
        assert_eq!(bait.multi_attacker, 9);
        assert_eq!(bait.badge_boost_pct, 25);
        assert_eq!(bait.total_attack, 11);

        // Rounding down with 50% badges: 7 * 1.5 = 10.5 -> 10
        // Double(1) + 1-combo(1) + 4-attackers(5) = 7, +50% (6 bits) -> 10
        let rounded = calculate_attack(ClearKind::Double, false, 1, false, 4, 6);
        assert_eq!(rounded.total_attack, 10);

        // Cap at 20 lines even with 100% badges (30+ bits)
        let capped = calculate_attack(ClearKind::TSpinTriple, true, 10, true, 8, 30);
        assert_eq!(capped.total_attack, 20);
    }

    #[test]
    fn test_badge_thresholds() {
        assert_eq!(badge_boost_percent(0), 0);
        assert_eq!(badge_boost_percent(1), 0);
        assert_eq!(badge_boost_percent(2), 25);
        assert_eq!(badge_boost_percent(5), 25);
        assert_eq!(badge_boost_percent(6), 50);
        assert_eq!(badge_boost_percent(13), 50);
        assert_eq!(badge_boost_percent(14), 75);
        assert_eq!(badge_boost_percent(29), 75);
        assert_eq!(badge_boost_percent(30), 100);
    }

    #[test]
    fn test_garbage_queue_cap_stages_and_cancel() {
        let mut q = GarbageQueue::default();
        assert_eq!(q.enqueue("p1".into(), 8, 3), 8);
        assert_eq!(q.enqueue("p2".into(), 8, 5), 4); // Capped at 12 total
        assert_eq!(q.total_lines(), 12);

        // Front chunk starts Yellow, second chunk starts Queued
        assert_eq!(q.chunks[0].stage, GarbageStage::Yellow);
        assert_eq!(q.chunks[1].stage, GarbageStage::Queued);

        // Top 10 phase: 500ms per stage -> 1500ms reaches Ready
        q.tick(500, 10);
        assert_eq!(q.chunks[0].stage, GarbageStage::Red);
        q.tick(500, 10);
        assert_eq!(q.chunks[0].stage, GarbageStage::Flashing);
        q.tick(500, 10);
        assert_eq!(q.chunks[0].stage, GarbageStage::Ready);

        // Canceling 10 cancels all 8 of p1 and 2 of p2, promoting p2 to Yellow
        let (canceled, leftover) = q.cancel(10);
        assert_eq!(canceled, 10);
        assert_eq!(leftover, 0);
        assert_eq!(q.total_lines(), 2);
        assert_eq!(q.chunks[0].attacker_id, "p2");
        assert_eq!(q.chunks[0].stage, GarbageStage::Yellow);
    }

    #[test]
    fn test_gravity_lookup_table() {
        assert_eq!(gravity_level(0), 1);
        assert_eq!(gravity_frames_per_row(1), 60);
        assert_eq!(gravity_level(44), 1);
        assert_eq!(gravity_level(45), 2);
        assert_eq!(gravity_frames_per_row(2), 54);
        assert_eq!(gravity_level(180), 5);
        assert_eq!(gravity_frames_per_row(5), 30);
        assert_eq!(gravity_level(450), 11);
        assert_eq!(gravity_frames_per_row(11), 3);
    }

    #[test]
    fn test_exact_ppt2_attack_table() {
        // Single sends 0 even with many attackers & badges
        let s = calculate_attack_with_rules(RuleSet::Ppt2, ClearKind::Single, false, 0, false, 6, 30);
        assert_eq!(s.total_attack, 0);
        assert_eq!(s.multi_attacker, 0);
        assert_eq!(s.badge_boost_pct, 0);

        // 1-combo (2nd consecutive clear) sends +0 in PPT2
        let c1 = calculate_attack_with_rules(RuleSet::Ppt2, ClearKind::Single, false, 1, false, 0, 0);
        assert_eq!(c1.total_attack, 0);

        // 2-combo (3rd consecutive clear) sends +1 even on a Single
        let c2 = calculate_attack_with_rules(RuleSet::Ppt2, ClearKind::Single, false, 2, false, 0, 0);
        assert_eq!(c2.total_attack, 1);

        // 4-combo Double: base 1 + combo 2 = 3
        let c4 = calculate_attack_with_rules(RuleSet::Ppt2, ClearKind::Double, false, 4, false, 0, 0);
        assert_eq!(c4.total_attack, 3);

        // B2B Tetris: 4 + 1 = 5 (no badge boost)
        let b2b_t = calculate_attack_with_rules(RuleSet::Ppt2, ClearKind::Tetris, true, 0, false, 4, 30);
        assert_eq!(b2b_t.total_attack, 5);

        // Perfect Clear sends flat 10 lines regardless of line clear or combo
        let pc = calculate_attack_with_rules(RuleSet::Ppt2, ClearKind::Tetris, true, 6, true, 0, 0);
        assert_eq!(pc.total_attack, 10);
        assert_eq!(pc.perfect_clear, 10);
    }

    #[test]
    fn test_ppt2_garbage_queue_cap_and_hole_trimming() {
        let mut q = GarbageQueue::default();
        assert_eq!(
            q.enqueue_with_rules("p1".into(), vec![1, 1, 2, 2, 3], RuleSet::Ppt2),
            5
        );
        assert_eq!(
            q.enqueue_with_rules("p2".into(), vec![4; 20], RuleSet::Ppt2),
            15 // Capped at 20 total in PPT2
        );
        assert_eq!(q.total_lines(), 20);

        // Partially canceling 2 lines trims the front 2 hole columns
        let (canceled, leftover) = q.cancel(2);
        assert_eq!(canceled, 2);
        assert_eq!(leftover, 0);
        assert_eq!(q.chunks[0].lines, 3);
        assert_eq!(q.chunks[0].hole_cols, vec![2, 2, 3]);
        assert_eq!(q.chunks[0].hole_col, 2);
    }
}
