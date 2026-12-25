use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock, Weak};
use std::time::{Duration, Instant};

use dashmap::DashMap;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::bot::{BotBrain, BotDifficulty};
use crate::rules::{
    badge_boost_percent, badge_tier, calculate_attack_with_rules, gravity_frames_per_row,
    gravity_level, ClearKind, GarbageChunk, GarbageQueue, RuleSet, TargetMode,
};
use crate::tetris::Board;

pub const MAX_PLAYERS: usize = 20;

const BOT_NAMES: &[&str] = &[
    "MinoBot", "SpinMaster", "T-Rex", "PixelAce", "WellDig", "DropZone", "LineCleo", "StackFox",
    "Skyline", "Hexa", "TurboL", "BrickWizard", "QuadQueen", "KOBait", "GhostZ", "BadgeHunt",
    "ClearCat", "GridKnight", "NeonJ", "SoftDrop",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomPhase {
    Lobby,
    Countdown,
    Playing,
    Results,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttackBeam {
    pub from_id: String,
    pub to_id: String,
    pub lines: u8,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KoEvent {
    pub victim_id: String,
    pub victim_name: String,
    pub killer_id: Option<String>,
    pub killer_name: Option<String>,
    pub placement: usize,
    pub badges_transferred: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerLobbyInfo {
    pub id: String,
    pub name: String,
    pub is_bot: bool,
    pub connected: bool,
    pub alive: bool,
    pub kos: u32,
    pub badges: u8,
    pub badge_bits: u32,
    pub badge_boost_pct: u32,
    pub placement: Option<usize>,
    pub lines_cleared: u32,
    pub attacks_sent: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TvPlayerView {
    pub id: String,
    pub name: String,
    pub is_bot: bool,
    pub connected: bool,
    pub alive: bool,
    pub placement: Option<usize>,
    pub kos: u32,
    pub badges: u8,
    pub badge_bits: u32,
    pub badge_boost_pct: u32,
    pub stack_height: u8,
    pub pending_garbage: u8,
    pub pending_chunks: Vec<GarbageChunk>,
    pub target_mode: TargetMode,
    pub resolved_targets: Vec<String>,
    pub attacker_count: usize,
    pub hold_piece: Option<u8>,
    pub next_pieces: Vec<u8>,
    pub combo: u32,
    pub b2b: bool,
    pub lines_cleared: u32,
    pub attacks_sent: u32,
    pub board: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RosterTargetChip {
    pub id: String,
    pub name: String,
    pub is_bot: bool,
    pub alive: bool,
    pub stack_height: u8,
    pub badges: u8,
    pub badge_bits: u32,
    pub targeting_me: bool,
    pub kos: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoomSummary {
    pub code: String,
    pub phase: RoomPhase,
    pub ruleset: RuleSet,
    pub total_players: usize,
    pub human_players: usize,
    pub bot_players: usize,
    pub tv_count: usize,
    pub alive_count: usize,
    pub age_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    RoomJoined {
        room_code: String,
        role: String,
        player_id: Option<String>,
        player_token: Option<String>,
        tv_token: Option<String>,
        phase: RoomPhase,
        bot_difficulty: BotDifficulty,
        ruleset: RuleSet,
    },
    RoomClosed {
        message: String,
    },
    Error {
        message: String,
    },
    Kicked {
        message: String,
    },
    TvState {
        room_code: String,
        phase: RoomPhase,
        countdown_secs: u8,
        alive_count: usize,
        total_players: usize,
        gravity_level: u8,
        gravity_frames: u32,
        bot_difficulty: BotDifficulty,
        ruleset: RuleSet,
        players: Vec<TvPlayerView>,
        recent_beams: Vec<AttackBeam>,
        recent_kos: Vec<KoEvent>,
    },
    GameStarted {
        room_code: String,
        seed: u64,
        gravity_level: u8,
        gravity_frames: u32,
        total_players: usize,
        ruleset: RuleSet,
    },
    CountdownTick {
        seconds: u8,
    },
    PlayerState {
        phase: RoomPhase,
        ruleset: RuleSet,
        alive_count: usize,
        total_players: usize,
        gravity_level: u8,
        gravity_frames: u32,
        you_alive: bool,
        placement: Option<usize>,
        kos: u32,
        badges: u8,
        badge_bits: u32,
        badge_boost_pct: u32,
        target_mode: TargetMode,
        manual_target_id: Option<String>,
        resolved_targets: Vec<String>,
        attacker_count: usize,
        pending_chunks: Vec<GarbageChunk>,
        roster: Vec<RosterTargetChip>,
    },
    ApplyGarbage {
        lines: u8,
        hole_col: u8,
        hole_cols: Vec<u8>,
        attacker_id: String,
    },
    AttackFeedback {
        clear_label: String,
        total_attack: u8,
        canceled: u8,
        sent: u8,
        combo: u32,
        b2b: bool,
    },
    MatchResults {
        standings: Vec<PlayerLobbyInfo>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    // Host / TV controls
    AddBots {
        count: usize,
    },
    FillBots,
    RemoveBots,
    KickPlayer {
        player_id: String,
    },
    SetBotDifficulty {
        difficulty: BotDifficulty,
    },
    SetRuleSet {
        ruleset: RuleSet,
    },
    StartGame,
    ReturnToLobby,
    // Player controls
    SetTargetMode {
        mode: TargetMode,
        target_id: Option<String>,
    },
    PlayerSnapshot {
        board: Vec<u8>,
        stack_height: u8,
        hold_piece: Option<u8>,
        next_pieces: Vec<u8>,
        b2b: bool,
        combo: u32,
    },
    PieceLocked {
        clear_kind: ClearKind,
        perfect_clear: bool,
        was_b2b: bool,
        combo: u32,
        lines_cleared_total: u32,
    },
    PlayerTopOut,
}

#[derive(Debug)]
pub enum RoomCommand {
    AttachTv {
        conn_id: String,
        tx: mpsc::UnboundedSender<ServerMsg>,
    },
    DetachTv {
        conn_id: String,
    },
    JoinPlayer {
        conn_id: String,
        name: String,
        token: Option<String>,
        tx: mpsc::UnboundedSender<ServerMsg>,
    },
    DetachPlayer {
        player_id: String,
        conn_id: String,
    },
    ClientAction {
        player_id: Option<String>,
        is_tv: bool,
        msg: ClientMsg,
    },
    Shutdown,
}

struct PlayerSlot {
    id: String,
    conn_id: String,
    token: String,
    name: String,
    is_bot: bool,
    connected: bool,
    disconnected_at: Option<Instant>,
    tx: Option<mpsc::UnboundedSender<ServerMsg>>,

    alive: bool,
    placement: Option<usize>,
    kos: u32,
    badge_bits: u32,
    lines_cleared: u32,
    attacks_sent: u32,

    stack_height: u8,
    snapshot: Vec<u8>,
    hold_piece: Option<u8>,
    next_pieces: Vec<u8>,
    b2b: bool,
    combo: u32,

    target_mode: TargetMode,
    manual_target_id: Option<String>,
    resolved_targets: Vec<String>,
    recent_attackers: HashMap<String, Instant>,
    last_attacker: Option<String>,
    garbage_queue: GarbageQueue,

    bot_state: Option<(Board, BotBrain)>,
}

impl PlayerSlot {
    fn new_human(
        id: String,
        conn_id: String,
        token: String,
        name: String,
        tx: mpsc::UnboundedSender<ServerMsg>,
    ) -> Self {
        Self {
            id,
            conn_id,
            token,
            name,
            is_bot: false,
            connected: true,
            disconnected_at: None,
            tx: Some(tx),
            alive: true,
            placement: None,
            kos: 0,
            badge_bits: 0,
            lines_cleared: 0,
            attacks_sent: 0,
            stack_height: 0,
            snapshot: vec![0; 200],
            hold_piece: None,
            next_pieces: Vec::new(),
            b2b: false,
            combo: 0,
            target_mode: TargetMode::Random,
            manual_target_id: None,
            resolved_targets: Vec::new(),
            recent_attackers: HashMap::new(),
            last_attacker: None,
            garbage_queue: GarbageQueue::default(),
            bot_state: None,
        }
    }

    fn new_bot(id: String, name: String, difficulty: BotDifficulty, seed: u64, offset_ms: u32) -> Self {
        let board = Board::new(seed);
        let snapshot = board.visible_snapshot_with_active();
        let next_pieces = board.bag.peek_n(6).into_iter().map(|p| p.color_id()).collect();
        Self {
            id,
            conn_id: String::new(),
            token: String::new(),
            name,
            is_bot: true,
            connected: true,
            disconnected_at: None,
            tx: None,
            alive: true,
            placement: None,
            kos: 0,
            badge_bits: 0,
            lines_cleared: 0,
            attacks_sent: 0,
            stack_height: 0,
            snapshot,
            hold_piece: None,
            next_pieces,
            b2b: false,
            combo: 0,
            target_mode: TargetMode::Random,
            manual_target_id: None,
            resolved_targets: Vec::new(),
            recent_attackers: HashMap::new(),
            last_attacker: None,
            garbage_queue: GarbageQueue::default(),
            bot_state: Some((board, BotBrain::new(difficulty, offset_ms))),
        }
    }

    fn reset_for_match(&mut self, seed: u64, bot_difficulty: BotDifficulty, idx: usize) {
        self.alive = true;
        self.placement = None;
        self.kos = 0;
        self.badge_bits = 0;
        self.lines_cleared = 0;
        self.attacks_sent = 0;
        self.stack_height = 0;
        self.snapshot = vec![0; 200];
        self.hold_piece = None;
        self.next_pieces.clear();
        self.b2b = false;
        self.combo = 0;
        self.target_mode = TargetMode::Random;
        self.manual_target_id = None;
        self.resolved_targets.clear();
        self.recent_attackers.clear();
        self.last_attacker = None;
        self.garbage_queue = GarbageQueue::default();

        if self.is_bot {
            let board = Board::new(seed);
            self.snapshot = board.visible_snapshot_with_active();
            self.next_pieces = board.bag.peek_n(6).into_iter().map(|p| p.color_id()).collect();
            self.bot_state = Some((board, BotBrain::new(bot_difficulty, (idx as u32) * 110)));
        } else {
            self.bot_state = None;
        }
    }

    fn send(&self, msg: ServerMsg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(msg);
        }
    }
}

#[derive(Debug, Clone)]
struct RoomMeta {
    phase: RoomPhase,
    ruleset: RuleSet,
    total_players: usize,
    human_players: usize,
    bot_players: usize,
    tv_count: usize,
    alive_count: usize,
    created_at: Instant,
}

impl RoomMeta {
    fn new() -> Self {
        Self {
            phase: RoomPhase::Lobby,
            ruleset: RuleSet::default(),
            total_players: 0,
            human_players: 0,
            bot_players: 0,
            tv_count: 0,
            alive_count: 0,
            created_at: Instant::now(),
        }
    }

    fn to_summary(&self, code: &str) -> RoomSummary {
        RoomSummary {
            code: code.to_string(),
            phase: self.phase,
            ruleset: self.ruleset,
            total_players: self.total_players,
            human_players: self.human_players,
            bot_players: self.bot_players,
            tv_count: self.tv_count,
            alive_count: self.alive_count,
            age_secs: self.created_at.elapsed().as_secs(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RoomLimits {
    pub max_rooms: usize,
    pub idle_empty_timeout: Duration,
    pub max_lifetime: Duration,
}

#[derive(Clone)]
pub struct RoomHandle {
    pub code: String,
    pub tv_token: String,
    pub cmd_tx: mpsc::UnboundedSender<RoomCommand>,
    meta: Arc<RwLock<RoomMeta>>,
}

pub struct RoomRegistry {
    rooms: DashMap<String, RoomHandle>,
    limits: RoomLimits,
}

impl RoomRegistry {
    pub fn new(limits: RoomLimits) -> Arc<Self> {
        Arc::new(Self {
            rooms: DashMap::new(),
            limits,
        })
    }

    pub fn max_rooms(&self) -> usize {
        self.limits.max_rooms
    }

    pub fn create_room(self: &Arc<Self>) -> Result<RoomHandle, String> {
        if self.rooms.len() >= self.limits.max_rooms {
            return Err(format!(
                "Maximum number of open lobbies ({}) reached. Close an existing lobby first.",
                self.limits.max_rooms
            ));
        }

        loop {
            let code = generate_room_code();
            if self.rooms.contains_key(&code) {
                continue;
            }
            let tv_token = Uuid::new_v4().to_string();
            let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
            let meta = Arc::new(RwLock::new(RoomMeta::new()));
            let handle = RoomHandle {
                code: code.clone(),
                tv_token: tv_token.clone(),
                cmd_tx,
                meta: meta.clone(),
            };
            self.rooms.insert(code.clone(), handle.clone());
            tokio::spawn(run_room_actor(
                code,
                tv_token,
                cmd_rx,
                meta,
                Arc::downgrade(self),
                self.limits,
            ));
            return Ok(handle);
        }
    }

    pub fn get_room(&self, code: &str) -> Option<RoomHandle> {
        self.rooms.get(&code.to_uppercase()).map(|r| r.value().clone())
    }

    pub fn list_rooms(&self) -> Vec<RoomSummary> {
        let mut summaries: Vec<RoomSummary> = self
            .rooms
            .iter()
            .map(|entry| {
                let handle = entry.value();
                let guard = handle.meta.read().unwrap_or_else(|e| e.into_inner());
                guard.to_summary(&handle.code)
            })
            .collect();
        summaries.sort_by(|a, b| a.age_secs.cmp(&b.age_secs).then_with(|| a.code.cmp(&b.code)));
        summaries
    }

    pub fn close_room(&self, code: &str) -> bool {
        if let Some((_, handle)) = self.rooms.remove(&code.to_uppercase()) {
            let _ = handle.cmd_tx.send(RoomCommand::Shutdown);
            true
        } else {
            false
        }
    }

    pub fn clear_all_rooms(&self) -> usize {
        let codes: Vec<String> = self.rooms.iter().map(|entry| entry.key().clone()).collect();
        let mut cleared = 0usize;
        for code in codes {
            if let Some((_, handle)) = self.rooms.remove(&code) {
                let _ = handle.cmd_tx.send(RoomCommand::Shutdown);
                cleared += 1;
            }
        }
        cleared
    }
}

fn generate_room_code() -> String {
    const CHARS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut rng = rand::thread_rng();
    (0..4)
        .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
        .collect()
}

struct RoomState {
    code: String,
    tv_token: String,
    phase: RoomPhase,
    bot_difficulty: BotDifficulty,
    ruleset: RuleSet,
    match_seed: u64,
    players: Vec<PlayerSlot>,
    tv_conns: HashMap<String, mpsc::UnboundedSender<ServerMsg>>,

    countdown_remaining_ms: u32,
    last_countdown_sec: u8,

    match_started_at: Option<Instant>,
    gravity_level: u8,

    hole_rng: StdRng,
    current_hole_col: u8,
    next_id_seq: u32,

    recent_beams: Vec<AttackBeam>,
    recent_kos: Vec<KoEvent>,
}

impl RoomState {
    fn new(code: String) -> Self {
        Self {
            code,
            tv_token: String::new(),
            phase: RoomPhase::Lobby,
            bot_difficulty: BotDifficulty::Normal,
            ruleset: RuleSet::default(),
            match_seed: 1,
            players: Vec::new(),
            tv_conns: HashMap::new(),
            countdown_remaining_ms: 0,
            last_countdown_sec: 0,
            match_started_at: None,
            gravity_level: 1,
            hole_rng: StdRng::from_entropy(),
            current_hole_col: 4,
            next_id_seq: 1,
            recent_beams: Vec::new(),
            recent_kos: Vec::new(),
        }
    }

    fn sync_meta(&self, meta: &RwLock<RoomMeta>) {
        let mut guard = meta.write().unwrap_or_else(|e| e.into_inner());
        guard.phase = self.phase;
        guard.ruleset = self.ruleset;
        guard.total_players = self.players.len();
        guard.human_players = self.players.iter().filter(|p| !p.is_bot).count();
        guard.bot_players = self.players.iter().filter(|p| p.is_bot).count();
        guard.tv_count = self.tv_conns.len();
        guard.alive_count = self.alive_count();
    }

    fn alive_count(&self) -> usize {
        self.players.iter().filter(|p| p.alive).count()
    }

    fn pick_different_col(&mut self, avoid: u8) -> u8 {
        let mut col = self.hole_rng.gen_range(0..9u8);
        if col >= avoid {
            col += 1;
        }
        col
    }

    fn generate_garbage_holes(&mut self, lines: u8) -> Vec<u8> {
        let n = usize::from(lines);
        if n == 0 {
            return Vec::new();
        }
        match self.ruleset {
            RuleSet::Tetris99 => {
                // Tetris 99 garbage stays clean per attack, shifting column occasionally between attacks
                if self.hole_rng.gen_bool(0.35) {
                    self.current_hole_col = self.hole_rng.gen_range(0..10);
                }
                vec![self.current_hole_col; n]
            }
            RuleSet::Ppt2 => {
                // PPT2 Tetris-vs-Tetris garbage:
                // - ~10% chance the first line matches the previously-sent hole column (90% switch)
                // - ~70% chance each consecutive line in the same attack keeps the same hole column
                let mut col = if self.hole_rng.gen_bool(0.90) {
                    self.pick_different_col(self.current_hole_col)
                } else {
                    self.current_hole_col
                };
                let mut holes = Vec::with_capacity(n);
                holes.push(col);
                for _ in 1..n {
                    if self.hole_rng.gen_bool(0.30) {
                        col = self.pick_different_col(col);
                    }
                    holes.push(col);
                }
                self.current_hole_col = col;
                holes
            }
        }
    }

    fn broadcast_tv(&mut self) {
        if self.tv_conns.is_empty() {
            return;
        }
        let alive_count = self.alive_count();
        let total_players = self.players.len();
        let gravity_frames = gravity_frames_per_row(self.gravity_level);
        let uses_badges = self.ruleset.uses_badges();

        let players: Vec<TvPlayerView> = self
            .players
            .iter()
            .map(|p| {
                let attacker_count = self.attacker_count_for(&p.id);
                TvPlayerView {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    is_bot: p.is_bot,
                    connected: p.connected,
                    alive: p.alive,
                    placement: p.placement,
                    kos: p.kos,
                    badges: if uses_badges { badge_tier(p.badge_bits) } else { 0 },
                    badge_bits: if uses_badges { p.badge_bits } else { 0 },
                    badge_boost_pct: if uses_badges { badge_boost_percent(p.badge_bits) } else { 0 },
                    stack_height: p.stack_height,
                    pending_garbage: p.garbage_queue.total_lines(),
                    pending_chunks: p.garbage_queue.chunks.iter().cloned().collect(),
                    target_mode: p.target_mode,
                    resolved_targets: p.resolved_targets.clone(),
                    attacker_count,
                    hold_piece: p.hold_piece,
                    next_pieces: p.next_pieces.clone(),
                    combo: p.combo,
                    b2b: p.b2b,
                    lines_cleared: p.lines_cleared,
                    attacks_sent: p.attacks_sent,
                    board: p.snapshot.clone(),
                }
            })
            .collect();

        let msg = ServerMsg::TvState {
            room_code: self.code.clone(),
            phase: self.phase,
            countdown_secs: self.last_countdown_sec,
            alive_count,
            total_players,
            gravity_level: self.gravity_level,
            gravity_frames,
            bot_difficulty: self.bot_difficulty,
            ruleset: self.ruleset,
            players,
            recent_beams: std::mem::take(&mut self.recent_beams),
            recent_kos: self.recent_kos.clone(),
        };

        self.tv_conns.retain(|_, tx| tx.send(msg.clone()).is_ok());
    }

    fn broadcast_players(&self) {
        let alive_count = self.alive_count();
        let total_players = self.players.len();
        let gravity_frames = gravity_frames_per_row(self.gravity_level);
        let uses_badges = self.ruleset.uses_badges();

        for p in &self.players {
            if p.is_bot || !p.connected {
                continue;
            }
            let attacker_count = self.attacker_count_for(&p.id);
            let roster: Vec<RosterTargetChip> = self
                .players
                .iter()
                .filter(|other| other.id != p.id)
                .map(|other| RosterTargetChip {
                    id: other.id.clone(),
                    name: other.name.clone(),
                    is_bot: other.is_bot,
                    alive: other.alive,
                    stack_height: other.stack_height,
                    badges: if uses_badges { badge_tier(other.badge_bits) } else { 0 },
                    badge_bits: if uses_badges { other.badge_bits } else { 0 },
                    targeting_me: other.alive && other.resolved_targets.contains(&p.id),
                    kos: other.kos,
                })
                .collect();

            p.send(ServerMsg::PlayerState {
                phase: self.phase,
                ruleset: self.ruleset,
                alive_count,
                total_players,
                gravity_level: self.gravity_level,
                gravity_frames,
                you_alive: p.alive,
                placement: p.placement,
                kos: p.kos,
                badges: if uses_badges { badge_tier(p.badge_bits) } else { 0 },
                badge_bits: if uses_badges { p.badge_bits } else { 0 },
                badge_boost_pct: if uses_badges { badge_boost_percent(p.badge_bits) } else { 0 },
                target_mode: p.target_mode,
                manual_target_id: p.manual_target_id.clone(),
                resolved_targets: p.resolved_targets.clone(),
                attacker_count,
                pending_chunks: p.garbage_queue.chunks.iter().cloned().collect(),
                roster,
            });
        }
    }

    fn attacker_count_for(&self, victim_id: &str) -> usize {
        let mut set: HashSet<&str> = HashSet::new();
        for other in &self.players {
            if other.alive && other.id != victim_id && other.resolved_targets.iter().any(|t| t == victim_id) {
                set.insert(other.id.as_str());
            }
        }
        if let Some(victim) = self.players.iter().find(|p| p.id == victim_id) {
            let now = Instant::now();
            for (att_id, at) in &victim.recent_attackers {
                if now.duration_since(*at) <= Duration::from_secs(6)
                    && self.players.iter().any(|p| p.id == *att_id && p.alive)
                {
                    set.insert(att_id.as_str());
                }
            }
        }
        set.len()
    }

    fn recompute_targets(&mut self) {
        let alive_ids: Vec<String> = self
            .players
            .iter()
            .filter(|p| p.alive)
            .map(|p| p.id.clone())
            .collect();

        if alive_ids.len() <= 1 {
            for p in &mut self.players {
                p.resolved_targets.clear();
            }
            return;
        }

        // Snapshot living players metadata for target resolution
        let meta: Vec<(String, u8, u8, u32, Vec<String>, Vec<String>)> = self
            .players
            .iter()
            .map(|p| {
                let now = Instant::now();
                let recent: Vec<String> = p
                    .recent_attackers
                    .iter()
                    .filter(|(_, at)| now.duration_since(**at) <= Duration::from_secs(6))
                    .map(|(k, _)| k.clone())
                    .collect();
                (
                    p.id.clone(),
                    p.stack_height,
                    p.garbage_queue.total_lines(),
                    p.badge_bits,
                    p.resolved_targets.clone(),
                    recent,
                )
            })
            .collect();

        let mut rng = rand::thread_rng();

        for p in &mut self.players {
            if !p.alive {
                p.resolved_targets.clear();
                continue;
            }
            let candidates: Vec<&(String, u8, u8, u32, Vec<String>, Vec<String>)> = meta
                .iter()
                .filter(|(id, ..)| *id != p.id && alive_ids.contains(id))
                .collect();
            if candidates.is_empty() {
                p.resolved_targets.clear();
                continue;
            }

            p.resolved_targets = match p.target_mode {
                TargetMode::Manual => {
                    if let Some(tid) = &p.manual_target_id {
                        if alive_ids.contains(tid) && tid != &p.id {
                            vec![tid.clone()]
                        } else {
                            let pick = &candidates[rng.gen_range(0..candidates.len())].0;
                            p.manual_target_id = Some(pick.clone());
                            vec![pick.clone()]
                        }
                    } else {
                        let pick = &candidates[rng.gen_range(0..candidates.len())].0;
                        p.manual_target_id = Some(pick.clone());
                        vec![pick.clone()]
                    }
                }
                TargetMode::Random => {
                    // Keep existing random target while they are still alive
                    if let Some(existing) = p.resolved_targets.first() {
                        if p.resolved_targets.len() == 1 && alive_ids.contains(existing) && existing != &p.id {
                            continue;
                        }
                    }
                    let pick = &candidates[rng.gen_range(0..candidates.len())].0;
                    vec![pick.clone()]
                }
                TargetMode::Kos => {
                    let best = candidates
                        .iter()
                        .max_by_key(|(_, h, pg, ..)| (*h, *pg))
                        .unwrap();
                    vec![best.0.clone()]
                }
                TargetMode::Badges => {
                    let best = candidates
                        .iter()
                        .max_by_key(|(_, h, _, bits, ..)| (*bits, *h))
                        .unwrap();
                    vec![best.0.clone()]
                }
                TargetMode::Attackers => {
                    let mut attackers: Vec<String> = candidates
                        .iter()
                        .filter(|(_, _, _, _, their_targets, _)| their_targets.contains(&p.id))
                        .map(|(id, ..)| id.clone())
                        .collect();
                    if let Some((_, _, _, _, _, recent)) = meta.iter().find(|(id, ..)| *id == p.id) {
                        for r in recent {
                            if alive_ids.contains(r) && r != &p.id && !attackers.contains(r) {
                                attackers.push(r.clone());
                            }
                        }
                    }
                    if attackers.is_empty() {
                        // Fall back to existing or random single target until someone targets you
                        if let Some(existing) = p.resolved_targets.first() {
                            if alive_ids.contains(existing) && existing != &p.id {
                                vec![existing.clone()]
                            } else {
                                vec![candidates[rng.gen_range(0..candidates.len())].0.clone()]
                            }
                        } else {
                            vec![candidates[rng.gen_range(0..candidates.len())].0.clone()]
                        }
                    } else {
                        attackers
                    }
                }
            };
        }
    }

    fn add_bots(&mut self, count: usize) {
        if self.phase != RoomPhase::Lobby {
            return;
        }
        let available = MAX_PLAYERS.saturating_sub(self.players.len());
        let to_add = count.min(available);
        let existing_names: HashSet<String> =
            self.players.iter().map(|p| p.name.clone()).collect();

        let mut pool: Vec<&str> = BOT_NAMES.to_vec();
        pool.shuffle(&mut rand::thread_rng());

        for i in 0..to_add {
            let id = format!("b{}", self.next_id_seq);
            self.next_id_seq += 1;
            let base = pool
                .iter()
                .find(|&&n| !existing_names.contains(n) && !self.players.iter().any(|p| p.name == n))
                .copied()
                .unwrap_or("CPU");
            let name = if self.players.iter().any(|p| p.name == base) {
                format!("{base}-{}", self.next_id_seq)
            } else {
                base.to_string()
            };
            let seed = rand::random::<u64>();
            let bot = PlayerSlot::new_bot(
                id,
                name,
                self.bot_difficulty,
                seed,
                ((self.players.len() + i) as u32) * 95,
            );
            self.players.push(bot);
        }
    }

    fn remove_bots(&mut self) {
        if self.phase != RoomPhase::Lobby {
            return;
        }
        self.players.retain(|p| !p.is_bot);
    }

    fn start_countdown(&mut self) {
        if self.players.is_empty() {
            return;
        }
        if self.phase != RoomPhase::Lobby && self.phase != RoomPhase::Results {
            return;
        }
        self.match_seed = u64::from(rand::random::<u32>().max(1));
        self.recent_beams.clear();
        self.recent_kos.clear();
        self.gravity_level = 1;
        self.match_started_at = None;

        for (idx, p) in self.players.iter_mut().enumerate() {
            p.reset_for_match(self.match_seed, self.bot_difficulty, idx);
        }

        self.phase = RoomPhase::Countdown;
        self.countdown_remaining_ms = 3000;
        self.last_countdown_sec = 3;
        self.recompute_targets();

        for p in &self.players {
            if !p.is_bot {
                p.send(ServerMsg::CountdownTick { seconds: 3 });
            }
        }
        self.broadcast_tv();
        self.broadcast_players();
    }

    fn begin_playing(&mut self) {
        self.phase = RoomPhase::Playing;
        self.match_started_at = Some(Instant::now());
        self.gravity_level = 1;
        self.recompute_targets();

        let total = self.players.len();
        let frames = gravity_frames_per_row(1);
        for p in &self.players {
            if !p.is_bot {
                p.send(ServerMsg::GameStarted {
                    room_code: self.code.clone(),
                    seed: self.match_seed,
                    gravity_level: 1,
                    gravity_frames: frames,
                    total_players: total,
                    ruleset: self.ruleset,
                });
            }
        }
        self.broadcast_tv();
        self.broadcast_players();
    }

    fn handle_clear_and_attack(
        &mut self,
        attacker_idx: usize,
        clear_kind: ClearKind,
        perfect_clear: bool,
        was_b2b: bool,
        combo: u32,
        lines_cleared_total: u32,
    ) {
        let attacker_id = self.players[attacker_idx].id.clone();
        self.players[attacker_idx].lines_cleared = lines_cleared_total;

        if clear_kind == ClearKind::None {
            return;
        }

        let attacker_count = self.attacker_count_for(&attacker_id);
        let badge_bits = self.players[attacker_idx].badge_bits;
        let breakdown = calculate_attack_with_rules(
            self.ruleset,
            clear_kind,
            was_b2b,
            combo,
            perfect_clear,
            attacker_count,
            badge_bits,
        );

        let (canceled, net_send) = self.players[attacker_idx]
            .garbage_queue
            .cancel(breakdown.total_attack);

        let targets = self.players[attacker_idx].resolved_targets.clone();
        let mut sent_total = 0u8;

        if net_send > 0 && !targets.is_empty() {
            let hole_cols = self.generate_garbage_holes(net_send);
            let mut label = clear_kind.label().to_string();
            if perfect_clear {
                label = "PERFECT CLEAR".to_string();
            } else if was_b2b && clear_kind.is_difficult() {
                label = format!("B2B {label}");
            }
            if combo >= 1 {
                label = format!("{label} • {}x", combo);
            }

            let now = Instant::now();
            let ruleset = self.ruleset;
            for tid in &targets {
                if let Some(victim) = self.players.iter_mut().find(|p| p.id == *tid && p.alive) {
                    let accepted = victim.garbage_queue.enqueue_with_rules(
                        attacker_id.clone(),
                        hole_cols.clone(),
                        ruleset,
                    );
                    victim.recent_attackers.insert(attacker_id.clone(), now);
                    victim.last_attacker = Some(attacker_id.clone());
                    if accepted > 0 {
                        sent_total = sent_total.max(accepted);
                    }
                    self.recent_beams.push(AttackBeam {
                        from_id: attacker_id.clone(),
                        to_id: tid.clone(),
                        lines: net_send,
                        label: label.clone(),
                    });
                }
            }
            self.players[attacker_idx].attacks_sent += u32::from(net_send) * (targets.len() as u32);
        }

        if !self.players[attacker_idx].is_bot {
            let clear_label = if perfect_clear {
                "PERFECT CLEAR".to_string()
            } else {
                clear_kind.label().to_string()
            };
            self.players[attacker_idx].send(ServerMsg::AttackFeedback {
                clear_label,
                total_attack: breakdown.total_attack,
                canceled,
                sent: if sent_total > 0 { net_send } else { 0 },
                combo,
                b2b: was_b2b && clear_kind.is_difficult() && !perfect_clear,
            });
        }
    }

    fn eliminate_player(&mut self, victim_idx: usize) {
        if !self.players[victim_idx].alive {
            return;
        }
        let alive_before = self.alive_count();
        self.players[victim_idx].alive = false;
        self.players[victim_idx].placement = Some(alive_before);

        let victim_id = self.players[victim_idx].id.clone();
        let victim_name = self.players[victim_idx].name.clone();
        let victim_bits = self.players[victim_idx].badge_bits;

        let killer_id = self.players[victim_idx]
            .garbage_queue
            .front_attacker()
            .map(|s| s.to_string())
            .or_else(|| self.players[victim_idx].last_attacker.clone());

        let mut killer_name = None;
        let transferred = if self.ruleset.uses_badges() {
            1 + victim_bits
        } else {
            0
        };

        if let Some(ref kid) = killer_id {
            if let Some(killer) = self.players.iter_mut().find(|p| p.id == *kid && p.alive) {
                killer.kos += 1;
                if self.ruleset.uses_badges() {
                    killer.badge_bits += transferred;
                }
                killer_name = Some(killer.name.clone());
            }
        }

        self.recent_kos.insert(
            0,
            KoEvent {
                victim_id,
                victim_name,
                killer_id,
                killer_name,
                placement: alive_before,
                badges_transferred: transferred,
            },
        );
        self.recent_kos.truncate(8);

        self.recompute_targets();
        self.check_match_end();
    }

    fn check_match_end(&mut self) {
        if self.phase != RoomPhase::Playing {
            return;
        }
        let alive_indices: Vec<usize> = self
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.alive)
            .map(|(i, _)| i)
            .collect();

        let total = self.players.len();
        let should_finish = (total > 1 && alive_indices.len() <= 1) || (total <= 1 && alive_indices.is_empty());

        if should_finish {
            if alive_indices.len() == 1 {
                let winner_idx = alive_indices[0];
                self.players[winner_idx].placement = Some(1);
            }
            self.phase = RoomPhase::Results;
            let standings = self.build_standings();

            for p in &self.players {
                if !p.is_bot {
                    p.send(ServerMsg::MatchResults {
                        standings: standings.clone(),
                    });
                }
            }
            self.broadcast_tv();
            self.broadcast_players();
        }
    }

    fn build_standings(&self) -> Vec<PlayerLobbyInfo> {
        let uses_badges = self.ruleset.uses_badges();
        let mut standings: Vec<PlayerLobbyInfo> = self
            .players
            .iter()
            .map(|p| PlayerLobbyInfo {
                id: p.id.clone(),
                name: p.name.clone(),
                is_bot: p.is_bot,
                connected: p.connected,
                alive: p.alive,
                kos: p.kos,
                badges: if uses_badges { badge_tier(p.badge_bits) } else { 0 },
                badge_bits: if uses_badges { p.badge_bits } else { 0 },
                badge_boost_pct: if uses_badges { badge_boost_percent(p.badge_bits) } else { 0 },
                placement: p.placement,
                lines_cleared: p.lines_cleared,
                attacks_sent: p.attacks_sent,
            })
            .collect();
        standings.sort_by_key(|s| s.placement.unwrap_or(99));
        standings
    }

    fn tick(&mut self, dt_ms: u32) {
        match self.phase {
            RoomPhase::Lobby => {
                let before = self.players.len();
                self.players.retain(|p| {
                    p.is_bot
                        || p.connected
                        || p.disconnected_at
                            .is_none_or(|at| at.elapsed() < Duration::from_secs(8))
                });
                if self.players.len() != before {
                    self.broadcast_tv();
                    self.broadcast_players();
                }
            }
            RoomPhase::Results => {}
            RoomPhase::Countdown => {
                self.countdown_remaining_ms = self.countdown_remaining_ms.saturating_sub(dt_ms);
                let sec = ((self.countdown_remaining_ms + 999) / 1000) as u8;
                if self.countdown_remaining_ms == 0 {
                    self.last_countdown_sec = 0;
                    self.begin_playing();
                } else if sec != self.last_countdown_sec {
                    self.last_countdown_sec = sec;
                    for p in &self.players {
                        if !p.is_bot {
                            p.send(ServerMsg::CountdownTick { seconds: sec });
                        }
                    }
                }
            }
            RoomPhase::Playing => {
                let alive = self.alive_count();
                let ruleset = self.ruleset;
                if let Some(started_at) = self.match_started_at {
                    self.gravity_level = gravity_level(started_at.elapsed().as_secs());
                }

                // Tick garbage queues
                for p in &mut self.players {
                    if p.alive {
                        p.garbage_queue.tick_with_rules(dt_ms, alive.max(1), ruleset);
                    }
                }

                // Step bots
                let mut bot_outcomes: Vec<(usize, crate::tetris::LockOutcome, u32)> = Vec::new();
                let mut bot_retarget: Vec<(usize, TargetMode)> = Vec::new();
                let mut bot_garbage_dead: Vec<usize> = Vec::new();

                for idx in 0..self.players.len() {
                    if !self.players[idx].is_bot || !self.players[idx].alive {
                        continue;
                    }
                    let id = self.players[idx].id.clone();
                    let attackers = self.attacker_count_for(&id);
                    let pending_total = self.players[idx].garbage_queue.total_lines();

                    let bot_step = if let Some((ref mut board, ref mut brain)) = self.players[idx].bot_state {
                        brain.target_rethink_ms += dt_ms;
                        if brain.target_rethink_ms >= 3500 {
                            brain.target_rethink_ms = 0;
                            if let Some(mode) = brain.pick_target_mode(pending_total, attackers) {
                                bot_retarget.push((idx, mode));
                            }
                        }

                        brain.elapsed_ms += dt_ms;
                        let interval = brain.difficulty.move_interval_ms();
                        if brain.elapsed_ms >= interval {
                            brain.elapsed_ms -= interval;
                            let outcome = brain.play_best_move(board, pending_total);
                            Some((
                                outcome,
                                board.lines_cleared_total,
                                board.stack_height(),
                                board.b2b,
                                board.combo.unwrap_or(0),
                                board.hold.map(|h| h.color_id()),
                                board.bag.peek_n(6).into_iter().map(|k| k.color_id()).collect::<Vec<u8>>(),
                                board.visible_snapshot_with_active(),
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some((outcome, lines_total, stack_h, b2b, combo, hold, next_p, snap)) = bot_step {
                        let slot = &mut self.players[idx];
                        slot.stack_height = stack_h;
                        slot.b2b = b2b;
                        slot.combo = combo;
                        slot.hold_piece = hold;
                        slot.next_pieces = next_p;
                        slot.snapshot = snap;
                        bot_outcomes.push((idx, outcome, lines_total));
                    }
                }

                for (idx, mode) in bot_retarget {
                    self.players[idx].target_mode = mode;
                }
                self.recompute_targets();

                let blocks_garbage = self.ruleset.blocks_garbage_during_combo();
                for (idx, outcome, lines_total) in bot_outcomes {
                    if outcome.lines_cleared > 0 {
                        self.handle_clear_and_attack(
                            idx,
                            outcome.clear_kind,
                            outcome.perfect_clear,
                            outcome.was_b2b_before,
                            outcome.combo_at_clear,
                            lines_total,
                        );
                    }

                    // In Tetris 99, clearing lines blocks ready garbage until a non-clearing lock.
                    // In PPT2, ready garbage that was not canceled still rises on piece lock.
                    let should_insert_garbage = outcome.lines_cleared == 0 || !blocks_garbage;
                    if should_insert_garbage && !outcome.topped_out {
                        if let Some(chunk) = self.players[idx].garbage_queue.pop_ready_attack() {
                            self.players[idx].last_attacker = Some(chunk.attacker_id.clone());
                            let holes = if chunk.hole_cols.len() == usize::from(chunk.lines) {
                                chunk.hole_cols
                            } else {
                                vec![chunk.hole_col; usize::from(chunk.lines)]
                            };
                            let insert_res = if let Some((ref mut board, _)) = self.players[idx].bot_state {
                                let topped = board.insert_garbage_rows(&holes);
                                Some((
                                    topped,
                                    board.stack_height(),
                                    board.visible_snapshot_with_active(),
                                ))
                            } else {
                                None
                            };
                            if let Some((topped, stack_h, snap)) = insert_res {
                                let slot = &mut self.players[idx];
                                slot.stack_height = stack_h;
                                slot.snapshot = snap;
                                if topped {
                                    bot_garbage_dead.push(idx);
                                }
                            }
                        }
                    }

                    if outcome.topped_out {
                        self.eliminate_player(idx);
                    }
                }

                for idx in bot_garbage_dead {
                    self.eliminate_player(idx);
                }
            }
        }
    }

    fn handle_command(&mut self, cmd: RoomCommand) {
        match cmd {
            RoomCommand::Shutdown => {}
            RoomCommand::AttachTv { conn_id, tx } => {
                let _ = tx.send(ServerMsg::RoomJoined {
                    room_code: self.code.clone(),
                    role: "tv".to_string(),
                    player_id: None,
                    player_token: None,
                    tv_token: if self.tv_token.is_empty() {
                        None
                    } else {
                        Some(self.tv_token.clone())
                    },
                    phase: self.phase,
                    bot_difficulty: self.bot_difficulty,
                    ruleset: self.ruleset,
                });
                self.tv_conns.insert(conn_id, tx);
                self.broadcast_tv();
            }
            RoomCommand::DetachTv { conn_id } => {
                self.tv_conns.remove(&conn_id);
            }
            RoomCommand::JoinPlayer {
                conn_id,
                name,
                token,
                tx,
            } => {
                let clean_name = name.trim();
                let display_name = if clean_name.is_empty() {
                    format!("Player {}", self.players.len() + 1)
                } else {
                    clean_name.chars().take(14).collect()
                };

                // Reconnect existing player if matching token
                if let Some(ref tok) = token {
                    if !tok.is_empty() {
                        let total_players = self.players.len();
                        let standings = if self.phase == RoomPhase::Results {
                            Some(self.build_standings())
                        } else {
                            None
                        };
                        if let Some(existing) =
                            self.players.iter_mut().find(|p| !p.is_bot && p.token == *tok)
                        {
                            existing.conn_id = conn_id;
                            existing.connected = true;
                            existing.disconnected_at = None;
                            existing.tx = Some(tx);
                            if self.phase == RoomPhase::Lobby && !clean_name.is_empty() {
                                existing.name = display_name;
                            }
                            existing.send(ServerMsg::RoomJoined {
                                room_code: self.code.clone(),
                                role: "player".to_string(),
                                player_id: Some(existing.id.clone()),
                                player_token: Some(existing.token.clone()),
                                tv_token: None,
                                phase: self.phase,
                                bot_difficulty: self.bot_difficulty,
                                ruleset: self.ruleset,
                            });
                            match self.phase {
                                RoomPhase::Countdown => {
                                    existing.send(ServerMsg::CountdownTick {
                                        seconds: self.last_countdown_sec.max(1),
                                    });
                                }
                                RoomPhase::Playing => {
                                    existing.send(ServerMsg::GameStarted {
                                        room_code: self.code.clone(),
                                        seed: self.match_seed,
                                        gravity_level: self.gravity_level,
                                        gravity_frames: gravity_frames_per_row(self.gravity_level),
                                        total_players,
                                        ruleset: self.ruleset,
                                    });
                                }
                                RoomPhase::Results => {
                                    if let Some(standings) = standings {
                                        existing.send(ServerMsg::MatchResults { standings });
                                    }
                                }
                                RoomPhase::Lobby => {}
                            }
                            self.broadcast_tv();
                            self.broadcast_players();
                            return;
                        }
                    }
                }

                if self.phase != RoomPhase::Lobby {
                    let _ = tx.send(ServerMsg::Error {
                        message: "Match already in progress—wait for the next round!".to_string(),
                    });
                    return;
                }

                // If a disconnected player in Lobby rejoins with the same name after losing storage/token,
                // reclaim their slot cleanly instead of creating a duplicate.
                if !clean_name.is_empty() {
                    if let Some(existing) = self.players.iter_mut().find(|p| {
                        !p.is_bot && !p.connected && p.name.eq_ignore_ascii_case(&display_name)
                    }) {
                        let new_token = Uuid::new_v4().to_string();
                        existing.conn_id = conn_id;
                        existing.connected = true;
                        existing.disconnected_at = None;
                        existing.token = new_token.clone();
                        existing.name = display_name;
                        existing.tx = Some(tx);
                        existing.send(ServerMsg::RoomJoined {
                            room_code: self.code.clone(),
                            role: "player".to_string(),
                            player_id: Some(existing.id.clone()),
                            player_token: Some(new_token),
                            tv_token: None,
                            phase: self.phase,
                            bot_difficulty: self.bot_difficulty,
                            ruleset: self.ruleset,
                        });
                        self.broadcast_tv();
                        self.broadcast_players();
                        return;
                    }
                }

                if self.players.len() >= MAX_PLAYERS {
                    // Evict one bot if a human wants to join a full lobby
                    if let Some(bot_pos) = self.players.iter().rposition(|p| p.is_bot) {
                        self.players.remove(bot_pos);
                    } else {
                        let _ = tx.send(ServerMsg::Error {
                            message: "Room is full (20/20 human players).".to_string(),
                        });
                        return;
                    }
                }

                let pid = format!("p{}", self.next_id_seq);
                self.next_id_seq += 1;
                let ptoken = Uuid::new_v4().to_string();
                let player =
                    PlayerSlot::new_human(pid.clone(), conn_id, ptoken.clone(), display_name, tx);
                player.send(ServerMsg::RoomJoined {
                    room_code: self.code.clone(),
                    role: "player".to_string(),
                    player_id: Some(pid),
                    player_token: Some(ptoken),
                    tv_token: None,
                    phase: self.phase,
                    bot_difficulty: self.bot_difficulty,
                    ruleset: self.ruleset,
                });
                self.players.push(player);
                self.broadcast_tv();
                self.broadcast_players();
            }
            RoomCommand::DetachPlayer { player_id, conn_id } => {
                // Ignore stale disconnect events from a socket superseded by a reconnect
                let is_current_conn = self
                    .players
                    .iter()
                    .find(|p| p.id == player_id)
                    .is_some_and(|p| p.conn_id == conn_id);
                if !is_current_conn {
                    return;
                }
                if let Some(p) = self.players.iter_mut().find(|p| p.id == player_id) {
                    p.connected = false;
                    p.disconnected_at = Some(Instant::now());
                    p.tx = None;
                }
                self.broadcast_tv();
                self.broadcast_players();
            }
            RoomCommand::ClientAction {
                player_id,
                is_tv,
                msg,
            } => match msg {
                ClientMsg::AddBots { count } => {
                    if !is_tv {
                        return;
                    }
                    self.add_bots(count);
                    self.broadcast_tv();
                    self.broadcast_players();
                }
                ClientMsg::FillBots => {
                    if !is_tv {
                        return;
                    }
                    let needed = MAX_PLAYERS.saturating_sub(self.players.len());
                    self.add_bots(needed);
                    self.broadcast_tv();
                    self.broadcast_players();
                }
                ClientMsg::RemoveBots => {
                    if !is_tv {
                        return;
                    }
                    self.remove_bots();
                    self.broadcast_tv();
                    self.broadcast_players();
                }
                ClientMsg::KickPlayer {
                    player_id: target_id,
                } => {
                    if !is_tv || self.phase != RoomPhase::Lobby {
                        return;
                    }
                    if let Some(pos) = self.players.iter().position(|p| p.id == target_id) {
                        let removed = self.players.remove(pos);
                        if !removed.is_bot {
                            removed.send(ServerMsg::Kicked {
                                message: "You were removed from the lobby by the TV host."
                                    .to_string(),
                            });
                        }
                        self.broadcast_tv();
                        self.broadcast_players();
                    }
                }
                ClientMsg::SetBotDifficulty { difficulty } => {
                    if !is_tv {
                        return;
                    }
                    self.bot_difficulty = difficulty;
                    for p in &mut self.players {
                        if let Some((_, ref mut brain)) = p.bot_state {
                            brain.difficulty = difficulty;
                        }
                    }
                    self.broadcast_tv();
                }
                ClientMsg::SetRuleSet { ruleset } => {
                    if !is_tv || self.phase != RoomPhase::Lobby {
                        return;
                    }
                    self.ruleset = ruleset;
                    self.broadcast_tv();
                    self.broadcast_players();
                }
                ClientMsg::StartGame => {
                    if !is_tv {
                        return;
                    }
                    self.start_countdown();
                }
                ClientMsg::ReturnToLobby => {
                    if !is_tv {
                        return;
                    }
                    self.phase = RoomPhase::Lobby;
                    // Prune any human players who disconnected during the match/results
                    self.players.retain(|p| p.is_bot || p.connected);
                    for p in &mut self.players {
                        p.alive = true;
                        p.placement = None;
                        p.garbage_queue = GarbageQueue::default();
                    }
                    self.broadcast_tv();
                    self.broadcast_players();
                }
                ClientMsg::SetTargetMode { mode, target_id } => {
                    if let Some(pid) = player_id {
                        if let Some(p) = self.players.iter_mut().find(|p| p.id == pid) {
                            p.target_mode = mode;
                            p.manual_target_id = target_id;
                            // Force re-roll if Random was explicitly clicked
                            if mode == TargetMode::Random {
                                p.resolved_targets.clear();
                            }
                        }
                        self.recompute_targets();
                        self.broadcast_players();
                    }
                }
                ClientMsg::PlayerSnapshot {
                    board,
                    stack_height,
                    hold_piece,
                    next_pieces,
                    b2b,
                    combo,
                } => {
                    if let Some(pid) = player_id {
                        if let Some(p) = self.players.iter_mut().find(|p| p.id == pid) {
                            if board.len() == 200 {
                                p.snapshot = board;
                            }
                            p.stack_height = stack_height;
                            p.hold_piece = hold_piece;
                            p.next_pieces = next_pieces;
                            p.b2b = b2b;
                            p.combo = combo;
                        }
                    }
                }
                ClientMsg::PieceLocked {
                    clear_kind,
                    perfect_clear,
                    was_b2b,
                    combo,
                    lines_cleared_total,
                } => {
                    if self.phase != RoomPhase::Playing {
                        return;
                    }
                    if let Some(pid) = player_id {
                        if let Some(idx) = self.players.iter().position(|p| p.id == pid && p.alive) {
                            if clear_kind != ClearKind::None {
                                self.handle_clear_and_attack(
                                    idx,
                                    clear_kind,
                                    perfect_clear,
                                    was_b2b,
                                    combo,
                                    lines_cleared_total,
                                );
                            }

                            let should_insert_garbage = clear_kind == ClearKind::None
                                || !self.ruleset.blocks_garbage_during_combo();
                            if should_insert_garbage {
                                if let Some(chunk) =
                                    self.players[idx].garbage_queue.pop_ready_attack()
                                {
                                    let hole_cols = if chunk.hole_cols.len() == usize::from(chunk.lines) {
                                        chunk.hole_cols
                                    } else {
                                        vec![chunk.hole_col; usize::from(chunk.lines)]
                                    };
                                    self.players[idx].last_attacker = Some(chunk.attacker_id.clone());
                                    self.players[idx].send(ServerMsg::ApplyGarbage {
                                        lines: chunk.lines,
                                        hole_col: chunk.hole_col,
                                        hole_cols,
                                        attacker_id: chunk.attacker_id,
                                    });
                                }
                            }
                            self.recompute_targets();
                            self.broadcast_players();
                        }
                    }
                }
                ClientMsg::PlayerTopOut => {
                    if self.phase == RoomPhase::Playing {
                        if let Some(pid) = player_id {
                            if let Some(idx) =
                                self.players.iter().position(|p| p.id == pid && p.alive)
                            {
                                self.eliminate_player(idx);
                                self.broadcast_tv();
                                self.broadcast_players();
                            }
                        }
                    }
                }
            },
        }
    }
}

async fn run_room_actor(
    code: String,
    tv_token: String,
    mut cmd_rx: mpsc::UnboundedReceiver<RoomCommand>,
    meta: Arc<RwLock<RoomMeta>>,
    registry: Weak<RoomRegistry>,
    limits: RoomLimits,
) {
    let mut state = RoomState::new(code);
    state.tv_token = tv_token;
    state.sync_meta(&meta);
    let created_at = Instant::now();
    let mut empty_since: Option<Instant> = Some(Instant::now());
    let mut tick_interval = tokio::time::interval(Duration::from_millis(50));
    let mut tick_counter: u32 = 0;

    let close_all_clients = |state: &mut RoomState, message: &str| {
        let msg = ServerMsg::RoomClosed {
            message: message.to_string(),
        };
        for tx in state.tv_conns.values() {
            let _ = tx.send(msg.clone());
        }
        for p in &state.players {
            if !p.is_bot {
                p.send(msg.clone());
            }
        }
        state.tv_conns.clear();
        state.players.clear();
    };

    loop {
        tokio::select! {
            cmd_opt = cmd_rx.recv() => {
                let Some(cmd) = cmd_opt else {
                    break;
                };
                if matches!(cmd, RoomCommand::Shutdown) {
                    close_all_clients(&mut state, "This lobby was closed.");
                    state.sync_meta(&meta);
                    break;
                }
                state.handle_command(cmd);
                let has_connected_client = !state.tv_conns.is_empty()
                    || state.players.iter().any(|p| !p.is_bot && p.connected);
                if has_connected_client {
                    empty_since = None;
                } else if empty_since.is_none() {
                    empty_since = Some(Instant::now());
                }
                state.sync_meta(&meta);
            }
            _ = tick_interval.tick() => {
                tick_counter = tick_counter.wrapping_add(1);
                let prev_phase = state.phase;
                let prev_alive = state.alive_count();
                let prev_players = state.players.len();
                state.tick(50);

                if state.phase != prev_phase
                    || state.alive_count() != prev_alive
                    || state.players.len() != prev_players
                {
                    state.sync_meta(&meta);
                }

                // Broadcast TV at 10 Hz (every 100ms) and Players at 5 Hz (every 200ms)
                if state.phase == RoomPhase::Playing || state.phase == RoomPhase::Countdown {
                    if tick_counter % 2 == 0 {
                        state.broadcast_tv();
                    }
                    if tick_counter % 4 == 0 {
                        state.broadcast_players();
                    }
                }

                // Check idle/max-lifetime expiry once per second
                if tick_counter % 20 == 0 {
                    let idle_expired = empty_since
                        .is_some_and(|since| since.elapsed() >= limits.idle_empty_timeout);
                    let lifetime_expired = created_at.elapsed() >= limits.max_lifetime;
                    if idle_expired || lifetime_expired {
                        if let Some(reg) = registry.upgrade() {
                            reg.rooms.remove(&state.code);
                        }
                        let reason = if idle_expired {
                            "This lobby was closed due to inactivity."
                        } else {
                            "This lobby reached its maximum session duration and was closed."
                        };
                        close_all_clients(&mut state, reason);
                        state.sync_meta(&meta);
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_tv_can_start_game_and_manage_lobby() {
        let mut room = RoomState::new("TEST".to_string());
        let (tx1, _rx1) = mpsc::unbounded_channel();
        let (tx2, _rx2) = mpsc::unbounded_channel();

        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c1".into(),
            name: "Alice".into(),
            token: None,
            tx: tx1,
        });
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c2".into(),
            name: "Bob".into(),
            token: None,
            tx: tx2,
        });

        // Player attempts to start game or add bots -> ignored
        room.handle_command(RoomCommand::ClientAction {
            player_id: Some("p1".into()),
            is_tv: false,
            msg: ClientMsg::StartGame,
        });
        assert_eq!(room.phase, RoomPhase::Lobby);

        room.handle_command(RoomCommand::ClientAction {
            player_id: Some("p1".into()),
            is_tv: false,
            msg: ClientMsg::FillBots,
        });
        assert_eq!(room.players.len(), 2);

        // TV starts game -> enters Countdown
        room.handle_command(RoomCommand::ClientAction {
            player_id: None,
            is_tv: true,
            msg: ClientMsg::StartGame,
        });
        assert_eq!(room.phase, RoomPhase::Countdown);
    }

    #[test]
    fn test_reconnect_ignores_stale_detach_from_old_socket() {
        let mut room = RoomState::new("TEST".to_string());
        let (tx1, mut rx1) = mpsc::unbounded_channel();
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "conn-old".into(),
            name: "Alice".into(),
            token: None,
            tx: tx1,
        });

        let token = match rx1.try_recv().unwrap() {
            ServerMsg::RoomJoined { player_token, .. } => player_token.unwrap(),
            other => panic!("expected RoomJoined, got {other:?}"),
        };

        // Phone refreshes: new socket connects with same token before old socket closes
        let (tx2, _rx2) = mpsc::unbounded_channel();
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "conn-new".into(),
            name: "Alice".into(),
            token: Some(token),
            tx: tx2,
        });
        assert_eq!(room.players.len(), 1);
        assert_eq!(room.players[0].conn_id, "conn-new");

        // Old socket finally finishes closing -> DetachPlayer with conn-old MUST be ignored
        room.handle_command(RoomCommand::DetachPlayer {
            player_id: room.players[0].id.clone(),
            conn_id: "conn-old".into(),
        });
        assert_eq!(room.players.len(), 1);
        assert!(room.players[0].connected);
        assert!(room.players[0].tx.is_some());
    }

    #[test]
    fn test_tv_can_kick_player_and_return_to_lobby_prunes_disconnected() {
        let mut room = RoomState::new("TEST".to_string());
        let (tx1, mut rx1) = mpsc::unbounded_channel();
        let (tx2, _rx2) = mpsc::unbounded_channel();

        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c1".into(),
            name: "Alice".into(),
            token: None,
            tx: tx1,
        });
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c2".into(),
            name: "Bob".into(),
            token: None,
            tx: tx2,
        });
        // Drain initial RoomJoined + PlayerState
        while rx1.try_recv().is_ok() {}

        let p1_id = room.players[0].id.clone();

        // Non-TV kick is ignored
        room.handle_command(RoomCommand::ClientAction {
            player_id: Some(room.players[1].id.clone()),
            is_tv: false,
            msg: ClientMsg::KickPlayer {
                player_id: p1_id.clone(),
            },
        });
        assert_eq!(room.players.len(), 2);

        // TV kick removes p1 and notifies them
        room.handle_command(RoomCommand::ClientAction {
            player_id: None,
            is_tv: true,
            msg: ClientMsg::KickPlayer {
                player_id: p1_id,
            },
        });
        assert_eq!(room.players.len(), 1);
        assert!(matches!(rx1.try_recv().unwrap(), ServerMsg::Kicked { .. }));

        // Disconnect p2 during Playing, then TV returns to lobby -> p2 is pruned
        room.phase = RoomPhase::Playing;
        let p2_id = room.players[0].id.clone();
        room.handle_command(RoomCommand::DetachPlayer {
            player_id: p2_id,
            conn_id: "c2".into(),
        });
        assert_eq!(room.players.len(), 1);
        assert!(!room.players[0].connected);

        room.handle_command(RoomCommand::ClientAction {
            player_id: None,
            is_tv: true,
            msg: ClientMsg::ReturnToLobby,
        });
        assert_eq!(room.phase, RoomPhase::Lobby);
        assert!(room.players.is_empty());
    }

    #[test]
    fn test_lobby_reload_grace_period_and_reclaim_and_tv_only_play_again() {
        let mut room = RoomState::new("TEST".to_string());
        let (tx1, _rx1) = mpsc::unbounded_channel();
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c1".into(),
            name: "Jeff".into(),
            token: None,
            tx: tx1,
        });
        let p1_id = room.players[0].id.clone();

        // Reload disconnects socket in Lobby -> stays in grace period
        room.handle_command(RoomCommand::DetachPlayer {
            player_id: p1_id.clone(),
            conn_id: "c1".into(),
        });
        assert_eq!(room.players.len(), 1);
        assert!(!room.players[0].connected);

        // Rejoining without token by same name reclaims the disconnected slot cleanly
        let (tx2, _rx2) = mpsc::unbounded_channel();
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c2".into(),
            name: "jeff".into(),
            token: None,
            tx: tx2,
        });
        assert_eq!(room.players.len(), 1);
        assert_eq!(room.players[0].id, p1_id);
        assert!(room.players[0].connected);

        // After Results, player cannot trigger Play Again; only TV can
        room.phase = RoomPhase::Results;
        room.handle_command(RoomCommand::ClientAction {
            player_id: Some(p1_id.clone()),
            is_tv: false,
            msg: ClientMsg::StartGame,
        });
        assert_eq!(room.phase, RoomPhase::Results);

        room.handle_command(RoomCommand::ClientAction {
            player_id: None,
            is_tv: true,
            msg: ClientMsg::StartGame,
        });
        assert_eq!(room.phase, RoomPhase::Countdown);

        // Return to lobby, disconnect, simulate >8s elapsed -> pruned on tick
        room.phase = RoomPhase::Lobby;
        room.handle_command(RoomCommand::DetachPlayer {
            player_id: p1_id,
            conn_id: "c2".into(),
        });
        room.players[0].disconnected_at = Some(Instant::now() - Duration::from_secs(9));
        room.tick(50);
        assert!(room.players.is_empty());
    }

    #[test]
    fn test_ruleset_switching_and_ppt2_no_garbage_blocking() {
        let mut room = RoomState::new("TEST".to_string());
        assert_eq!(room.ruleset, RuleSet::Ppt2);

        let (tx1, mut rx1) = mpsc::unbounded_channel();
        let (tx2, _rx2) = mpsc::unbounded_channel();
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c1".into(),
            name: "Alice".into(),
            token: None,
            tx: tx1,
        });
        room.handle_command(RoomCommand::JoinPlayer {
            conn_id: "c2".into(),
            name: "Bob".into(),
            token: None,
            tx: tx2,
        });
        let p1_id = room.players[0].id.clone();

        // Player cannot change ruleset
        room.handle_command(RoomCommand::ClientAction {
            player_id: Some(p1_id.clone()),
            is_tv: false,
            msg: ClientMsg::SetRuleSet {
                ruleset: RuleSet::Tetris99,
            },
        });
        assert_eq!(room.ruleset, RuleSet::Ppt2);

        // TV can switch between Tetris99 and Ppt2 in lobby
        room.handle_command(RoomCommand::ClientAction {
            player_id: None,
            is_tv: true,
            msg: ClientMsg::SetRuleSet {
                ruleset: RuleSet::Tetris99,
            },
        });
        assert_eq!(room.ruleset, RuleSet::Tetris99);

        room.handle_command(RoomCommand::ClientAction {
            player_id: None,
            is_tv: true,
            msg: ClientMsg::SetRuleSet {
                ruleset: RuleSet::Ppt2,
            },
        });
        assert_eq!(room.ruleset, RuleSet::Ppt2);

        // In PPT2, ready garbage that isn't canceled still inserts even on a Single clear
        room.begin_playing();
        while rx1.try_recv().is_ok() {}
        room.players[0].garbage_queue.enqueue_with_rules(
            "p2".into(),
            vec![2, 2, 5],
            RuleSet::Ppt2,
        );
        room.players[0]
            .garbage_queue
            .tick_with_rules(1200, 2, RuleSet::Ppt2);

        room.handle_command(RoomCommand::ClientAction {
            player_id: Some(p1_id),
            is_tv: false,
            msg: ClientMsg::PieceLocked {
                clear_kind: ClearKind::Single,
                perfect_clear: false,
                was_b2b: false,
                combo: 0,
                lines_cleared_total: 1,
            },
        });

        let mut got_apply = false;
        while let Ok(msg) = rx1.try_recv() {
            if let ServerMsg::ApplyGarbage {
                lines, hole_cols, ..
            } = msg
            {
                assert_eq!(lines, 3);
                assert_eq!(hole_cols, vec![2, 2, 5]);
                got_apply = true;
            }
        }
        assert!(got_apply, "PPT2 should insert uncanceled ready garbage even on a Single clear");
    }
}
