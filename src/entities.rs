use crate::constants::*;
use rand::Rng;
use std::time::Instant;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnemyKind {
    Critter,
    Zombie,
    Ghost,
}

impl EnemyKind {
    pub(crate) fn move_interval_ms(self) -> u64 {
        match self {
            EnemyKind::Critter => CRITTER_MOVE_MS,
            EnemyKind::Zombie => ZOMBIE_MOVE_MS,
            EnemyKind::Ghost => GHOST_MOVE_MS,
        }
    }

    pub(crate) fn glyph(self) -> &'static str {
        match self {
            EnemyKind::Critter => "👾",
            EnemyKind::Zombie => "🧌",
            EnemyKind::Ghost => "👻",
        }
    }
}

pub struct Bomb {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) placed_at: Instant,
    pub(crate) range: usize,
    pub(crate) detonated: bool,
}

pub struct Explosion {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) expires_at: Instant,
}

pub struct Enemy {
    pub(crate) kind: EnemyKind,
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) dx: isize,
    pub(crate) dy: isize,
    pub(crate) last_move: Instant,
    pub(crate) alive: bool,
}

impl Enemy {
    pub(crate) fn new(kind: EnemyKind, x: usize, y: usize, now: Instant) -> Self {
        let dirs = [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)];
        let (dx, dy) = dirs[rand::thread_rng().gen_range(0..4)];
        Enemy {
            kind,
            x,
            y,
            dx,
            dy,
            last_move: now,
            alive: true,
        }
    }
}
