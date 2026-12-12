use crate::constants::*;
use crate::entities::*;
use crate::terrain::*;
use std::time::Duration;
use std::time::Instant;
pub struct Game {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) grid: Vec<Vec<Cell>>,
    pub(crate) player: (usize, usize),
    pub(crate) bombs: Vec<Bomb>,
    pub(crate) explosions: Vec<Explosion>,
    pub(crate) enemies: Vec<Enemy>,
    pub(crate) door_pos: (usize, usize),
    pub(crate) powerup_brick: Option<(usize, usize)>,
    pub(crate) powerup_kind: PowerupKind,
    pub(crate) score: u32,
    pub(crate) time_bonus: u32,
    pub(crate) last_timer_tick: Instant,
    pub(crate) level: u32,
    pub(crate) lives: u32,
    pub(crate) max_bombs: usize,
    pub(crate) bomb_range: usize,
    pub(crate) bomb_fuse_ms: u64,
    pub(crate) start_level: u32,
    pub(crate) timer_base: u32,
    pub(crate) timer_ratio: f32,
    pub(crate) has_detonator: bool,
    pub(crate) game_over: bool,
    pub(crate) won: bool,
    pub(crate) paused: bool,
    pub(crate) paused_at: Option<Instant>,
    pub(crate) pending_respawn_at: Option<Instant>,
    pub(crate) invincible_until: Option<Instant>,
    pub(crate) level_clear_pending: bool,
    pub(crate) frame: u64,
    pub(crate) sounds: Vec<Sound>,
}

impl Game {
    pub(crate) fn new(
        width: usize,
        height: usize,
        start_level: u32,
        timer_base: u32,
        timer_ratio: f32,
    ) -> Self {
        let start_level = start_level.clamp(1, WIN_LEVEL);
        let mut game = Game {
            width,
            height,
            grid: vec![vec![Cell::Empty; width]; height],
            player: (1, 1),
            bombs: Vec::new(),
            explosions: Vec::new(),
            enemies: Vec::new(),
            door_pos: (1, 1),
            powerup_brick: None,
            powerup_kind: PowerupKind::BombUp,
            score: 0,
            time_bonus: timer_base + (((width * height) as f32) * timer_ratio) as u32,
            last_timer_tick: Instant::now(),
            level: start_level,
            lives: STARTING_LIVES,
            max_bombs: 1,
            bomb_range: 1,
            bomb_fuse_ms: BOMB_FUSE_MS,
            start_level,
            timer_base,
            timer_ratio,
            has_detonator: false,
            game_over: false,
            won: false,
            paused: false,
            paused_at: None,
            pending_respawn_at: None,
            invincible_until: None,
            frame: 0,
            sounds: Vec::new(),
            level_clear_pending: false,
        };
        game.generate_level();
        game
    }

    pub(crate) fn is_frozen(&self) -> bool {
        self.game_over || self.won || self.paused || self.level_clear_pending
    }
    pub(crate) fn is_dying(&self) -> bool {
        self.pending_respawn_at.is_some()
    }

    /// Returns `false` on alternating ticks while dying so the player flashes on screen.
    pub(crate) fn player_visible(&self) -> bool {
        if self.is_dying() {
            (self.frame / 2) % 2 == 0
        } else {
            true
        }
    }

    pub(crate) fn respawn(&mut self) {
        self.player = (1, 1);
        // Intentionally keep self.bombs and self.explosions so active bombs still explode.
        self.pending_respawn_at = None;
        self.invincible_until = Some(Instant::now() + Duration::from_secs(3));
    }

    pub(crate) fn is_invincible(&self) -> bool {
        self.invincible_until.map_or(false, |t| Instant::now() < t)
    }
    pub(crate) fn toggle_pause(&mut self) {
        if self.game_over || self.won {
            return;
        }
        let now = Instant::now();
        if !self.paused {
            self.paused = true;
            self.paused_at = Some(now);
        } else {
            if let Some(paused_since) = self.paused_at.take() {
                let paused_dur = now.saturating_duration_since(paused_since);
                for bomb in &mut self.bombs {
                    bomb.placed_at += paused_dur;
                }
                if let Some(until) = self.invincible_until.as_mut() {
                    *until += paused_dur;
                }
                if let Some(respawn_at) = self.pending_respawn_at.as_mut() {
                    *respawn_at += paused_dur;
                }
                self.last_timer_tick += paused_dur;
            }
            self.paused = false;
        }
    }

    pub fn drain_sounds(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.sounds)
    }
}
