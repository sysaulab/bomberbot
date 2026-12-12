use crate::constants::*;
use crate::entities::*;
use crate::game::Game;
use crate::terrain::*;
use std::time::Duration;
use std::time::Instant;
impl Game {
    pub(crate) fn move_player(&mut self, dx: isize, dy: isize) {
        if self.is_frozen() || self.is_dying() {
            return;
        }

        let nx = self.player.0 as isize + dx;
        let ny = self.player.1 as isize + dy;
        if nx < 0 || ny < 0 || nx >= self.width as isize || ny >= self.height as isize {
            return;
        }
        let nx = nx as usize;
        let ny = ny as usize;

        match self.grid[ny][nx] {
            Cell::Solid | Cell::Brick => return,
            _ => {}
        }
        if self.bombs.iter().any(|b| b.x == nx && b.y == ny) {
            return;
        }
        if self.explosions.iter().any(|e| e.x == nx && e.y == ny) {
            return;
        }

        self.player = (nx, ny);

        if let Cell::Powerup(kind) = self.grid[ny][nx] {
            match kind {
                PowerupKind::BombUp => self.max_bombs += 1,
                PowerupKind::FireUp => self.bomb_range += 1,
                PowerupKind::LifeUp => self.lives += 1,
                PowerupKind::Detonator => self.has_detonator = true,
            }
            self.score += POWERUP_SCORE;
            self.grid[ny][nx] = Cell::Empty;
            self.sounds.push(Sound::Powerup);
        }

        if !self.is_invincible()
            && self
                .enemies
                .iter()
                .any(|e| e.alive && e.x == nx && e.y == ny)
        {
            if self.lives > 1 {
                self.lives -= 1;
                self.respawn();
            } else {
                self.game_over = true;
            }
            self.sounds.push(Sound::Death);
            return;
        }

        if self.grid[ny][nx] == Cell::Door && self.enemies.iter().all(|e| !e.alive) {
            self.level_clear_pending = true;
        }
    }

    pub(crate) fn place_bomb(&mut self) {
        if self.is_frozen() || self.is_dying() {
            return;
        }
        if self.bombs.len() >= self.max_bombs {
            return;
        }
        if self
            .bombs
            .iter()
            .any(|b| b.x == self.player.0 && b.y == self.player.1)
        {
            return;
        }
        self.bombs.push(Bomb {
            x: self.player.0,
            y: self.player.1,
            placed_at: Instant::now(),
            range: self.bomb_range,
            detonated: false,
        });
        self.sounds.push(Sound::Bomb);
    }
    pub(crate) fn detonate(&mut self) -> bool {
        if self.is_frozen() || self.is_dying() || !self.has_detonator || self.bombs.is_empty() {
            return false;
        }
        let now = Instant::now();
        if let Some(oldest) = self.bombs.iter_mut().min_by_key(|b| b.placed_at) {
            oldest.placed_at = now - Duration::from_millis(self.bomb_fuse_ms + 1);
            oldest.detonated = true;
            self.sounds.push(Sound::Explosion);
            return true;
        }
        false
    }
}
