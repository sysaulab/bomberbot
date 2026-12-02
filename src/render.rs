use crate::constants::*;
use crate::game::Game;
use crate::terrain::*;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Text,
    widgets::Paragraph,
    Frame,
};
impl Game {
    pub(crate) fn render(&mut self, frame: &mut Frame) {
        self.frame = self.frame.wrapping_add(1);
        let area = frame.area();

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(0)])
            .split(area);

        let alive_enemies = self.enemies.iter().filter(|e| e.alive).count();
        let bombs_ready = self.max_bombs.saturating_sub(self.bombs.len());
        let detonator = if self.has_detonator { "  |  🧨" } else { "" };
        let status = format!(
            " Level {}/{}  |  Score {}  |  ⏱ {}  |  💖 {}  |  💣 {}/{} (r{})  |  👾 {}{}",
            self.level,
            WIN_LEVEL,
            self.score,
            self.time_bonus,
            self.lives,
            bombs_ready,
            self.max_bombs,
            self.bomb_range,
            alive_enemies,
            detonator,
        );
        let status_par = Paragraph::new(status).style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_widget(status_par, chunks[0]);

        let mut lines = Vec::with_capacity(self.height);
        for y in 0..self.height {
            let mut line = String::with_capacity(self.width * 2);
            for x in 0..self.width {
                if self.explosions.iter().any(|e| e.x == x && e.y == y) {
                    line.push_str("🔥");
                } else if self.bombs.iter().any(|b| b.x == x && b.y == y) {
                    line.push_str("💣");
                } else if self.player.0 == x
                    && self.player.1 == y
                    && !(self.is_invincible() && (self.frame % 2 == 1))
                {
                    line.push_str("🤖");
                } else if let Some(enemy) = self
                    .enemies
                    .iter()
                    .find(|e| e.alive && e.x == x && e.y == y)
                {
                    line.push_str(enemy.kind.glyph());
                } else {
                    line.push_str(match self.grid[y][x] {
                        Cell::Empty => "  ",
                        Cell::Solid => "⬜",
                        Cell::Brick => "🧱",
                        Cell::Door => "🚪",
                        Cell::Powerup(PowerupKind::BombUp) => {
                            if self.frame % 2 == 1 {
                                "  "
                            } else {
                                "💣"
                            }
                        }
                        Cell::Powerup(PowerupKind::FireUp) => {
                            if self.frame % 2 == 1 {
                                "  "
                            } else {
                                "🔥"
                            }
                        }
                        Cell::Powerup(PowerupKind::LifeUp) => {
                            if self.frame % 2 == 1 {
                                "  "
                            } else {
                                "❤️"
                            }
                        }
                        Cell::Powerup(PowerupKind::Detonator) => {
                            if self.frame % 2 == 1 {
                                "  "
                            } else {
                                "🧨"
                            }
                        }
                    });
                }
            }
            lines.push(line);
        }

        let board_w = (self.width as u16).saturating_mul(2).min(chunks[1].width);
        let board_h = (self.height as u16).min(chunks[1].height);
        let board_x = chunks[1].x + chunks[1].width.saturating_sub(board_w) / 2;
        let board_y = chunks[1].y + chunks[1].height.saturating_sub(board_h) / 2;
        let board_rect = Rect {
            x: board_x,
            y: board_y,
            width: board_w,
            height: board_h,
        };

        let field =
            Paragraph::new(Text::from(lines.join("\n"))).style(Style::default().fg(Color::White));
        frame.render_widget(field, board_rect);

        if self.won {
            let banner = Paragraph::new("🏆 You win! 🏆 — R to restart, Q to quit")
                .style(
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                )
                .alignment(Alignment::Center);
            frame.render_widget(banner, centered_rect(area, 60, 1));
        } else if self.game_over {
            let banner = Paragraph::new("💀 GAME OVER — R to restart, Q to quit")
                .style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center);
            frame.render_widget(banner, centered_rect(area, 60, 1));
        } else if self.paused {
            let banner = Paragraph::new("⏸  PAUSED — P to resume")
                .style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )
                .alignment(Alignment::Center);
            frame.render_widget(banner, centered_rect(area, 60, 1));
        }
    }
}
pub(crate) fn centered_rect(area: Rect, percent_x: u16, height: u16) -> Rect {
    let w = area.width * percent_x / 100;
    let x = area.x + (area.width - w) / 2;
    let y = area.y + (area.height - height) / 2;
    Rect {
        x,
        y,
        width: w,
        height,
    }
}
