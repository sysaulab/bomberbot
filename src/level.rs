use crate::constants::*;
use crate::entities::*;
use crate::game::Game;
use crate::terrain::*;
use rand::seq::SliceRandom;
use rand::Rng;
use std::time::Instant;
impl Game {
    pub(crate) fn _brick_fill_ratio(&self) -> f64 {
        // Ramps from 10% (0.10) at level 1 to 90% (0.90) by level 50.
        let t = (self.level.saturating_sub(1).min(WIN_LEVEL - 1) as f64)
            / ((WIN_LEVEL - 1).max(1) as f64);
        0.10 + 0.80 * t
    }

    // -----------------------------------------------------------------------
    // Level generation & monster ratios
    // -----------------------------------------------------------------------

    pub(crate) fn level_progress(&self) -> f64 {
        (self.level.saturating_sub(1).min(WIN_LEVEL - 1) as f64) / ((WIN_LEVEL - 1).max(1) as f64)
    }

    pub(crate) fn filler_envelope_ratio(&self) -> f64 {
        // Total filler (bricks + enemies) ramps from 5% (0.05) to 95% (0.95).
        0.05 + 0.90 * self.level_progress()
    }

    pub(crate) fn enemy_filler_share(&self) -> f64 {
        // Enemies' share of the filler budget ramps from 20% (0.20) down to 5% (0.05).
        0.20 - 0.15 * self.level_progress()
    }

    pub(crate) fn _brick_filler_share(&self) -> f64 {
        // Bricks' share of the filler budget ramps from 80% (0.80) up to 95% (0.95).
        1.0 - self.enemy_filler_share()
    }

    pub(crate) fn monster_roster(&self, total: usize) -> Vec<EnemyKind> {
        // Level 1..=25:  Critter 100% -> 50%, Zombie 0% -> 50%, Ghost 0%
        // Level 26..=50: Critter 50%  -> 10%, Zombie 50% -> 30%, Ghost 0% -> 60%
        let (critter_ratio, zombie_ratio, ghost_ratio) = if self.level <= 25 {
            let p = (self.level.saturating_sub(1) as f64) / 24.0;
            (1.0 - 0.50 * p, 0.50 * p, 0.0)
        } else {
            let p = ((self.level - 25).min(25) as f64) / 25.0;
            (0.50 - 0.40 * p, 0.50 - 0.20 * p, 0.60 * p)
        };

        let mut roster = Vec::with_capacity(total);
        for idx in 0..total {
            let frac = (idx as f64 + 0.5) / (total.max(1) as f64);
            if frac < critter_ratio {
                roster.push(EnemyKind::Critter);
            } else if frac < critter_ratio + zombie_ratio {
                roster.push(EnemyKind::Zombie);
            } else if ghost_ratio > 0.0 {
                roster.push(EnemyKind::Ghost);
            } else {
                roster.push(EnemyKind::Zombie);
            }
        }
        roster
    }

    pub(crate) fn generate_level(&mut self) {
        let w = self.width;
        let h = self.height;
        let mut grid = vec![vec![Cell::Empty; w]; h];

        // solid border
        for x in 0..w {
            grid[0][x] = Cell::Solid;
            grid[h - 1][x] = Cell::Solid;
        }
        for y in 0..h {
            grid[y][0] = Cell::Solid;
            grid[y][w - 1] = Cell::Solid;
        }

        // pillars + collect candidate filler tiles (excluding border, pillars, and start pocket)
        let mut filler_candidates = Vec::new();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                if x % 2 == 0 && y % 2 == 0 {
                    grid[y][x] = Cell::Solid;
                } else if (x == 1 && y == 1)
                    || (x == 2 && y == 1 && w > 2)
                    || (x == 1 && y == 2 && h > 2)
                {
                    grid[y][x] = Cell::Empty;
                } else {
                    filler_candidates.push((x, y));
                }
            }
        }

        let mut rng = rand::thread_rng();
        filler_candidates.shuffle(&mut rng);

        let total_filler = ((filler_candidates.len() as f64) * self.filler_envelope_ratio())
            .round()
            .clamp(1.0, filler_candidates.len() as f64) as usize;

        let num_enemies = ((total_filler as f64) * self.enemy_filler_share())
            .round()
            .clamp(1.0, total_filler as f64) as usize;
        let num_bricks = total_filler.saturating_sub(num_enemies);

        let mut brick_cells = Vec::with_capacity(num_bricks);
        for &(x, y) in filler_candidates.iter().take(num_bricks) {
            grid[y][x] = Cell::Brick;
            brick_cells.push((x, y));
        }

        // hide the door under a brick, far from start if possible
        let far_candidates: Vec<(usize, usize)> = brick_cells
            .iter()
            .copied()
            .filter(|&(x, y)| (x + y) > 6)
            .collect();
        let door_pos = if !far_candidates.is_empty() {
            far_candidates[rng.gen_range(0..far_candidates.len())]
        } else if !brick_cells.is_empty() {
            brick_cells[rng.gen_range(0..brick_cells.len())]
        } else {
            (w - 3, h - 3)
        };

        if grid[door_pos.1][door_pos.0] != Cell::Brick {
            grid[door_pos.1][door_pos.0] = Cell::Door;
        }

        // pick one brick (distinct from the door) to hide a powerup under
        let powerup_candidates: Vec<(usize, usize)> = brick_cells
            .iter()
            .copied()
            .filter(|&p| p != door_pos)
            .collect();
        let powerup_brick = if !powerup_candidates.is_empty() {
            Some(powerup_candidates[rng.gen_range(0..powerup_candidates.len())])
        } else {
            None
        };

        let kinds = [
            PowerupKind::BombUp,
            PowerupKind::FireUp,
            PowerupKind::BombUp,
            PowerupKind::FireUp,
            PowerupKind::BombUp,
            PowerupKind::FireUp,
            PowerupKind::Detonator,
            PowerupKind::LifeUp,
        ];
        let powerup_kind = kinds[rng.gen_range(0..kinds.len())];

        // spawn enemies on empty tiles (preferring manhattan distance >= 5 from (1, 1))
        let now = Instant::now();
        let roster = self.monster_roster(num_enemies);
        let mut far_empty: Vec<(usize, usize)> = Vec::new();
        let mut fallback_empty: Vec<(usize, usize)> = Vec::new();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                if grid[y][x] == Cell::Empty && !(x == 1 && y == 1) {
                    let manhattan = (x as isize - 1).abs() + (y as isize - 1).abs();
                    if manhattan >= 5 {
                        far_empty.push((x, y));
                    } else {
                        fallback_empty.push((x, y));
                    }
                }
            }
        }
        far_empty.shuffle(&mut rng);
        fallback_empty.shuffle(&mut rng);
        far_empty.extend(fallback_empty);

        let mut enemies = Vec::with_capacity(num_enemies.min(far_empty.len()));
        for (i, &(x, y)) in far_empty.iter().take(num_enemies).enumerate() {
            enemies.push(Enemy::new(roster[i], x, y, now));
        }

        self.grid = grid;
        self.player = (1, 1);
        self.bombs.clear();
        self.explosions.clear();
        self.enemies = enemies;
        self.door_pos = door_pos;
        self.powerup_brick = powerup_brick;
        self.powerup_kind = powerup_kind;
        self.time_bonus =
            self.timer_base + (((self.width * self.height) as f32) * self.timer_ratio) as u32;
        self.last_timer_tick = now;
    }

    pub(crate) fn next_level(&mut self) {
        self.score += LEVEL_SCORE + self.time_bonus * TIME_BONUS_MULTIPLIER;
        self.sounds.push(Sound::LevelUp);
        if self.level >= WIN_LEVEL {
            self.won = true;
            return;
        }
        self.level += 1;
        self.lives += 1;
        self.generate_level();
    }
}
