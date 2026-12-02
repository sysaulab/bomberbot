use crate::constants::*;
use crate::entities::*;
use crate::game::Game;
use crate::terrain::*;
use rand::Rng;
use std::time::{Duration, Instant};
impl Game {
    pub(crate) fn update(&mut self) {
        if self.is_frozen() {
            return;
        }
        let now = Instant::now();

        // 0) decrement time bonus counter once per second (floored at 0)
        let elapsed_secs = now.duration_since(self.last_timer_tick).as_secs();
        if elapsed_secs > 0 {
            self.time_bonus = self.time_bonus.saturating_sub(elapsed_secs as u32);
            self.last_timer_tick += Duration::from_secs(elapsed_secs);
        }

        // 1) explode any bombs whose fuse has run out
        // 1) explode bombs whose fuse has run out (disabled on timer once detonator is owned),
        // or bombs triggered manually / via chain reaction
        let mut bombs_to_explode = Vec::new();
        for (i, bomb) in self.bombs.iter().enumerate() {
            let fuse_expired =
                now.duration_since(bomb.placed_at) >= Duration::from_millis(self.bomb_fuse_ms);
            if bomb.detonated || (!self.has_detonator && fuse_expired) {
                bombs_to_explode.push(i);
            }
        }

        let mut play_explosion_sfx = false;
        for i in bombs_to_explode.clone().into_iter().rev() {
            let bomb = self.bombs.remove(i);
            if !bomb.detonated {
                play_explosion_sfx = true;
            }
            let mut new_explosions = Vec::new();
            self.create_explosion(bomb.x, bomb.y, bomb.range, &mut new_explosions);

            for exp in &new_explosions {
                if let Some(pos) = self.bombs.iter().position(|b| b.x == exp.x && b.y == exp.y) {
                    self.bombs[pos].placed_at = now - Duration::from_millis(self.bomb_fuse_ms + 1);
                    self.bombs[pos].detonated = true;
                }
            }

            self.explosions.extend(new_explosions);
        }
        if play_explosion_sfx {
            self.sounds.push(Sound::Explosion);
        }

        // 2) expire explosions
        self.explosions.retain(|e| e.expires_at > now);

        // Complete deferred respawn once the flame animation finishes
        if let Some(respawn_at) = self.pending_respawn_at {
            if now >= respawn_at {
                self.respawn();
            }
        }

        // 3) enemies caught in fire die and award points
        let mut killed = 0u32;
        for enemy in &mut self.enemies {
            if !enemy.alive {
                continue;
            }
            if self
                .explosions
                .iter()
                .any(|e| e.x == enemy.x && e.y == enemy.y)
            {
                enemy.alive = false;
                killed += 1;
            }
        }
        self.score += killed * ENEMY_SCORE;
        if killed > 0 {
            self.sounds.push(Sound::Kill);
        }

        // 4) move each enemy on its own cadence
        for i in 0..self.enemies.len() {
            if !self.enemies[i].alive {
                continue;
            }
            let interval = self.enemies[i].kind.move_interval_ms();
            if now.duration_since(self.enemies[i].last_move) >= Duration::from_millis(interval) {
                self.move_enemy(i);
                self.enemies[i].last_move = now;
            }
        }

        // 5) player death checks
        let hit_by_fire = self
            .explosions
            .iter()
            .any(|e| e.x == self.player.0 && e.y == self.player.1);
        let hit_by_enemy = self
            .enemies
            .iter()
            .any(|e| e.alive && e.x == self.player.0 && e.y == self.player.1);

        if (hit_by_fire || hit_by_enemy)
            && !self.is_invincible()
            && !self.is_dying()
        {
            if self.lives > 1 {
                self.lives -= 1;
                self.sounds.push(Sound::Death);
                self.pending_respawn_at = Some(now + Duration::from_secs(1));
            } else {
                self.game_over = true;
                self.sounds.push(Sound::Death);
            }
        }
    }
    pub(crate) fn try_move_to(
        &self,
        kind: EnemyKind,
        x: usize,
        y: usize,
        dx: isize,
        dy: isize,
    ) -> Option<(usize, usize)> {
        let nx = x as isize + dx;
        let ny = y as isize + dy;
        if nx < 0 || ny < 0 || nx >= self.width as isize || ny >= self.height as isize {
            return None;
        }
        let nx = nx as usize;
        let ny = ny as usize;

        match self.grid[ny][nx] {
            Cell::Solid | Cell::Powerup(_) => return None,
            Cell::Brick if kind != EnemyKind::Ghost => return None,
            _ => {}
        }
        if self.bombs.iter().any(|b| b.x == nx && b.y == ny) {
            return None;
        }
        Some((nx, ny))
    }
    pub(crate) fn valid_moves(
        &self,
        kind: EnemyKind,
        x: usize,
        y: usize,
    ) -> Vec<(isize, isize, usize, usize)> {
        let dirs = [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)];
        dirs.into_iter()
            .filter_map(|(dx, dy)| {
                self.try_move_to(kind, x, y, dx, dy)
                    .map(|(nx, ny)| (dx, dy, nx, ny))
            })
            .collect()
    }
    pub(crate) fn move_enemy(&mut self, idx: usize) {
        let (kind, ex, ey, edx, edy) = {
            let e = &self.enemies[idx];
            (e.kind, e.x, e.y, e.dx, e.dy)
        };

        let options = self.valid_moves(kind, ex, ey);
        if options.is_empty() {
            return;
        }

        let is_intersection = options.len() > 2;

        let chosen = match kind {
            EnemyKind::Critter => {
                if let Some(&(dx, dy, nx, ny)) = options
                    .iter()
                    .find(|&(dx, dy, _, _)| *dx == edx && *dy == edy)
                {
                    (dx, dy, nx, ny)
                } else {
                    options[rand::thread_rng().gen_range(0..options.len())]
                }
            }
            EnemyKind::Zombie => {
                if is_intersection || !options.iter().any(|&(dx, dy, _, _)| dx == edx && dy == edy)
                {
                    let (px, py) = (self.player.0 as isize, self.player.1 as isize);
                    *options
                        .iter()
                        .min_by_key(|&&(_, _, nx, ny)| {
                            (nx as isize - px).abs() + (ny as isize - py).abs()
                        })
                        .unwrap()
                } else {
                    *options
                        .iter()
                        .find(|&(dx, dy, _, _)| *dx == edx && *dy == edy)
                        .unwrap()
                }
            }
            EnemyKind::Ghost => {
                let current_dir = if options.iter().any(|&(dx, dy, _, _)| dx == edx && dy == edy) {
                    (edx, edy)
                } else {
                    let first = options[0];
                    (first.0, first.1)
                };

                if is_intersection {
                    let roll: f64 = rand::thread_rng().gen();
                    let desired = if roll < 0.50 {
                        current_dir
                    } else if roll < 0.75 {
                        // left turn
                        (-current_dir.1, current_dir.0)
                    } else {
                        // right turn
                        (current_dir.1, -current_dir.0)
                    };

                    options
                        .iter()
                        .copied()
                        .find(|&(dx, dy, _, _)| (dx, dy) == desired)
                        .unwrap_or_else(|| options[rand::thread_rng().gen_range(0..options.len())])
                } else if let Some(&same) = options
                    .iter()
                    .find(|&(dx, dy, _, _)| *dx == current_dir.0 && *dy == current_dir.1)
                {
                    same
                } else {
                    options[rand::thread_rng().gen_range(0..options.len())]
                }
            }
        };

        self.enemies[idx].x = chosen.2;
        self.enemies[idx].y = chosen.3;
        self.enemies[idx].dx = chosen.0;
        self.enemies[idx].dy = chosen.1;
    }
    pub(crate) fn create_explosion(
        &mut self,
        x: usize,
        y: usize,
        range: usize,
        out: &mut Vec<Explosion>,
    ) {
        let expires = Instant::now() + Duration::from_millis(EXPLOSION_LIFETIME_MS);
        out.push(Explosion {
            x,
            y,
            expires_at: expires,
        });

        for (dx, dy) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
            for dist in 1..=range {
                let nx = x as isize + dx * dist as isize;
                let ny = y as isize + dy * dist as isize;
                if nx < 0 || ny < 0 || nx >= self.width as isize || ny >= self.height as isize {
                    break;
                }
                let nx = nx as usize;
                let ny = ny as usize;

                match self.grid[ny][nx] {
                    Cell::Solid => break,
                    Cell::Brick => {
                        if (nx, ny) == self.door_pos {
                            self.grid[ny][nx] = Cell::Door;
                        } else if Some((nx, ny)) == self.powerup_brick {
                            self.grid[ny][nx] = Cell::Powerup(self.powerup_kind);
                            self.powerup_brick = None;
                        } else {
                            self.grid[ny][nx] = Cell::Empty;
                            self.score += BRICK_SCORE;
                        }
                        out.push(Explosion {
                            x: nx,
                            y: ny,
                            expires_at: expires,
                        });
                        break;
                    }
                    Cell::Door => {
                        out.push(Explosion {
                            x: nx,
                            y: ny,
                            expires_at: expires,
                        });
                    }
                    Cell::Powerup(_) => {
                        out.push(Explosion {
                            x: nx,
                            y: ny,
                            expires_at: expires,
                        });
                    }
                    Cell::Empty => {
                        out.push(Explosion {
                            x: nx,
                            y: ny,
                            expires_at: expires,
                        });
                    }
                }
            }
        }
    }
}
