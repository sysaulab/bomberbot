pub(crate) const BOMB_FUSE_MS: u64 = 2500;
pub(crate) const EXPLOSION_LIFETIME_MS: u64 = 750;
pub(crate) const CRITTER_MOVE_MS: u64 = 400;
pub(crate) const ZOMBIE_MOVE_MS: u64 = 600;
pub(crate) const GHOST_MOVE_MS: u64 = 300;
pub(crate) const WIN_LEVEL: u32 = 50;

pub(crate) const BRICK_SCORE: u32 = 10;
pub(crate) const ENEMY_SCORE: u32 = 100;
pub(crate) const LEVEL_SCORE: u32 = 500;
pub(crate) const POWERUP_SCORE: u32 = 50;
pub(crate) const TIME_BONUS_MULTIPLIER: u32 = 5;

pub(crate) const STARTING_LIVES: u32 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sound {
    Bomb,
    Explosion,
    Powerup,
    LevelUp,
    Death,
    Kill,
}
