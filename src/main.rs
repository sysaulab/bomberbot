mod audio;
mod constants;
mod ending;
mod entities;
mod game;
mod level;
mod player;
mod render;
mod terrain;
mod update;

use audio::Audio;
use clap::Parser;
use constants::*;
use game::Game;

use std::{
    io,
    time::{Duration, Instant},
};

use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use gilrs::{Button, EventType, Gilrs};

use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Terminal,
};
use std::io::Write as IoWrite;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Gamepad mapping
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct GamepadMapping {
    up: Button,
    down: Button,
    left: Button,
    right: Button,
    bomb: Button,
    detonate: Button,
    pause: Button,
}

fn button_from_str(s: &str) -> Option<Button> {
    match s.trim() {
        "South" => Some(Button::South),
        "East" => Some(Button::East),
        "North" => Some(Button::North),
        "West" => Some(Button::West),
        "C" => Some(Button::C),
        "Z" => Some(Button::Z),
        "LeftTrigger" => Some(Button::LeftTrigger),
        "LeftTrigger2" => Some(Button::LeftTrigger2),
        "RightTrigger" => Some(Button::RightTrigger),
        "RightTrigger2" => Some(Button::RightTrigger2),
        "Select" => Some(Button::Select),
        "Start" => Some(Button::Start),
        "Mode" => Some(Button::Mode),
        "LeftThumb" => Some(Button::LeftThumb),
        "RightThumb" => Some(Button::RightThumb),
        "DPadUp" => Some(Button::DPadUp),
        "DPadDown" => Some(Button::DPadDown),
        "DPadLeft" => Some(Button::DPadLeft),
        "DPadRight" => Some(Button::DPadRight),
        "Unknown" => Some(Button::Unknown),
        _ => None,
    }
}

fn settings_path() -> Option<PathBuf> {
    audio::user_data_dir().map(|d| d.join("gamepad.toml"))
}

fn load_mapping(path: &Option<PathBuf>) -> Option<GamepadMapping> {
    let p = path.as_ref()?;
    let content = std::fs::read_to_string(p).ok()?;
    let mut up = None;
    let mut down = None;
    let mut left = None;
    let mut right = None;
    let mut bomb = None;
    let mut detonate = None;
    let mut pause = None;
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let parts: Vec<&str> = line.splitn(2, '=').collect();
        if parts.len() != 2 {
            continue;
        }
        let key = parts[0].trim();
        let val = parts[1].trim().trim_matches('"').trim();
        let btn = match button_from_str(val) {
            Some(b) => b,
            None => continue,
        };
        match key {
            "up" => up = Some(btn),
            "down" => down = Some(btn),
            "left" => left = Some(btn),
            "right" => right = Some(btn),
            "bomb" => bomb = Some(btn),
            "detonate" => detonate = Some(btn),
            "pause" => pause = Some(btn),
            _ => {}
        }
    }
    if let (Some(up), Some(down), Some(left), Some(right), Some(bomb), Some(detonate), Some(pause)) =
        (up, down, left, right, bomb, detonate, pause)
    {
        Some(GamepadMapping {
            up,
            down,
            left,
            right,
            bomb,
            detonate,
            pause,
        })
    } else {
        None
    }
}

fn run_mapping_prompt(g: &mut Gilrs, id: gilrs::GamepadId, sp: &Option<PathBuf>) -> GamepadMapping {
    fn map_one(g: &mut Gilrs, id: gilrs::GamepadId, name: &str) -> Button {
        println!("Please press {} on your gamepad...", name);
        let _ = io::stdout().flush();
        loop {
            while let Some(ev) = g.next_event() {
                if ev.id == id {
                    if let EventType::ButtonPressed(btn, _) = ev.event {
                        println!("  mapped to {:?}", btn);
                        let _ = io::stdout().flush();
                        return btn;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let m = GamepadMapping {
        up: map_one(g, id, "UP"),
        down: map_one(g, id, "DOWN"),
        left: map_one(g, id, "LEFT"),
        right: map_one(g, id, "RIGHT"),
        bomb: map_one(g, id, "BOMB"),
        detonate: map_one(g, id, "DETONATE"),
        pause: map_one(g, id, "PAUSE"),
    };
    if let Some(p) = sp.as_ref() {
        let content = format!(
            "up = \"{:?}\"\ndown = \"{:?}\"\nleft = \"{:?}\"\nright = \"{:?}\"\nbomb = \"{:?}\"\ndetonate = \"{:?}\"\npause = \"{:?}\"\n",
            m.up, m.down, m.left, m.right, m.bomb, m.detonate, m.pause
        );
        let _ = std::fs::write(p, content);
        println!("Saved gamepad mapping to {}", p.display());
        let _ = io::stdout().flush();
    }
    m
}

// ---------------------------------------------------------------------------
// High scores
// ---------------------------------------------------------------------------

fn high_score_dir() -> Option<PathBuf> {
    let d = audio::user_data_dir()?.join("highscores");
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

fn area_key(width: usize, height: usize) -> usize {
    width * height
}

fn load_high_scores(area: usize) -> Vec<(String, u32)> {
    let path = match high_score_dir() {
        Some(d) => d.join(format!("{}.txt", area)),
        None => return Vec::new(),
    };
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let mut v: Vec<(String, u32)> = Vec::new();
    for line in content.lines() {
        if let Some((name, score_str)) = line.rsplit_once('\t') {
            if let Ok(score) = score_str.trim().parse::<u32>() {
                v.push((name.trim().to_string(), score));
            }
        }
    }
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(10);
    v
}

fn save_high_score(area: usize, name: &str, score: u32) {
    let mut scores = load_high_scores(area);
    let clean_name = name.replace('\t', " ");
    scores.push((clean_name, score));
    scores.sort_by(|a, b| b.1.cmp(&a.1));
    // keep top 10
    scores.truncate(10);
    if let Some(d) = high_score_dir() {
        let path = d.join(format!("{}.txt", area));
        let mut out = String::new();
        for (n, s) in &scores {
            out.push_str(&format!("{}\t{}\n", n, s));
        }
        let _ = std::fs::write(path, out);
    }
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------

#[derive(Parser, Debug)]
#[command(name = "bomberbot", version, about = "Terminal Bomberman TUI game")]
struct Cli {
    /// Enable gamepad input (device index).
    #[arg(long, default_value_t = 0)]
    gamepad: usize,
    /// Disable all audio.
    #[arg(long)]
    no_audio: bool,
    /// Disable background music (SFX still play if audio enabled).
    #[arg(long)]
    no_music: bool,
    /// Field width (odd, min 9).
    #[arg(long, default_value_t = 15)]
    width: usize,
    /// Field height (odd, min 9).
    #[arg(long, default_value_t = 15)]
    height: usize,
    /// Starting level.
    #[arg(long, default_value_t = 1)]
    level: u32,
    /// Timer base seconds.
    #[arg(long, default_value_t = 15)]
    timer_base: u32,
    /// Timer ratio per level.
    #[arg(long, default_value_t = 0.33)]
    timer_ratio: f32,
    /// Player name used for high-score entries.
    #[arg(long, default_value = "Player One")]
    player_name: String,
}

fn run_level_bonus(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    game: &mut Game,
) {
    use crate::constants::TIME_BONUS_MULTIPLIER;
    let initial_tb = game.time_bonus;
    // Stillness before the count begins: show the pending bonus at rest.
    let _ = terminal.draw(|f| {
        let area = f.area();
        let w = area.width.min(60).max(20);
        let x = area.x + area.width.saturating_sub(w) / 2;
        let y = area.y + area.height / 2;
        let rect = Rect {
            x,
            y,
            width: w,
            height: 1,
        };
        let text = format!("Bonus = {}  Time = {}", LEVEL_SCORE, initial_tb);
        let p = Paragraph::new(text)
            .style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
            .alignment(Alignment::Center);
        f.render_widget(p, rect);
    });
    std::thread::sleep(Duration::from_secs(2));
    let mult = TIME_BONUS_MULTIPLIER;
    // Phase 1: time bonus counting down/up.
    for i in 0..=initial_tb {
        let bonus = LEVEL_SCORE + i * mult;
        let time = initial_tb - i;
        let _ = terminal.draw(|f| {
            let area = f.area();
            let w = area.width.min(60).max(20);
            let x = area.x + area.width.saturating_sub(w) / 2;
            let y = area.y + area.height / 2;
            let rect = Rect {
                x,
                y,
                width: w,
                height: 1,
            };
            let text = format!("Bonus = {}  Time = {}", bonus, time);
            let p = Paragraph::new(text)
                .style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center);
            f.render_widget(p, rect);
        });
        std::thread::sleep(Duration::from_millis(20));
    }
    let final_bonus_1 = LEVEL_SCORE + initial_tb * mult;
    let _ = terminal.draw(|f| {
        let area = f.area();
        let w = area.width.min(60).max(20);
        let x = area.x + area.width.saturating_sub(w) / 2;
        let y = area.y + area.height / 2;
        let rect = Rect {
            x,
            y,
            width: w,
            height: 1,
        };
        let text = format!("Bonus = {}  Time = {}", final_bonus_1, 0);
        let p = Paragraph::new(text)
            .style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
            .alignment(Alignment::Center);
        f.render_widget(p, rect);
    });
    std::thread::sleep(Duration::from_secs(2));

    game.score = game.score.saturating_add(LEVEL_SCORE + initial_tb * mult);
    game.time_bonus = 0;
    game.sounds.push(Sound::LevelUp);

    if game.level >= WIN_LEVEL {
        // Phase 2: lives bonus.
        let lives = game.lives;
        for i in 0..=lives {
            let bonus = i * 1000;
            let time = lives - i;
            let _ = terminal.draw(|f| {
                let area = f.area();
                let w = area.width.min(60).max(20);
                let x = area.x + area.width.saturating_sub(w) / 2;
                let y = area.y + area.height / 2;
                let rect = Rect {
                    x,
                    y,
                    width: w,
                    height: 1,
                };
                let text = format!("Bonus = {}  Life = {}", bonus, time);
                let p = Paragraph::new(text)
                    .style(Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                    .alignment(Alignment::Center);
                f.render_widget(p, rect);
            });
            std::thread::sleep(Duration::from_millis(50));
        }
        let final_bonus_2 = lives * 1000;
        let _ = terminal.draw(|f| {
            let area = f.area();
            let w = area.width.min(60).max(20);
            let x = area.x + area.width.saturating_sub(w) / 2;
            let y = area.y + area.height / 2;
            let rect = Rect {
                x,
                y,
                width: w,
                height: 1,
            };
            let text = format!("Bonus = {}  Life = {}", final_bonus_2, 0);
            let p = Paragraph::new(text)
                .style(Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center);
            f.render_widget(p, rect);
        });
        std::thread::sleep(Duration::from_secs(2));

        game.score = game.score.saturating_add(lives * 1000);
        game.won = true;
    } else {
        game.level += 1;
        game.lives += 1;
        game.generate_level();
    }
}

fn odd_min9(n: usize) -> usize {
    let v = if n % 2 == 0 { n.saturating_sub(1) } else { n };
    if v < 9 { 9 } else { v }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let gamepad_index = cli.gamepad;
    let no_audio = cli.no_audio;
    let no_music = cli.no_music;
    let mut width = cli.width;
    let mut height = cli.height;
    let mut start_level = cli.level;
    let mut timer_base = cli.timer_base;
    let mut timer_ratio = cli.timer_ratio;
    let player_name = cli.player_name;

    start_level = start_level.clamp(1, WIN_LEVEL);
    timer_base = timer_base.clamp(0, 120);
    timer_ratio = timer_ratio.clamp(0.0, 1.0);

    width = odd_min9(width);
    height = odd_min9(height);

    // gamepad init
    let mut gilrs = Gilrs::new().ok();
    let gamepad_id = if let Some(g) = gilrs.as_mut() {
        let mut connected: Vec<gilrs::GamepadId> = Vec::new();
        for _ in 0..50 {
            while let Some(ev) = g.next_event() {
                let _ = ev;
            }
            connected = g.gamepads().map(|(id, _)| id).collect();
            if !connected.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        connected.get(gamepad_index).copied()
    } else {
        None
    };

    let sp = settings_path();
    let mut mapping: Option<GamepadMapping> = None;
    if let (Some(g), Some(id)) = (gilrs.as_mut(), gamepad_id) {
        if let Some(m) = load_mapping(&sp) {
            println!("Loaded gamepad mapping from gamepad.toml");
            let _ = io::stdout().flush();
            mapping = Some(m);
        } else {
            mapping = Some(run_mapping_prompt(g, id, &sp));
        }
    } else {
        if gamepad_index > 0 || gilrs.is_some() {
            println!(
                "No gamepad found at index {}; using keyboard only.",
                gamepad_index
            );
            let _ = io::stdout().flush();
        }
    }

    // audio setup
    let (audio, audio_muted): (Option<Audio>, Option<Arc<AtomicBool>>) = if no_audio {
        (None, None)
    } else {
        match Audio::new(no_music) {
            Some(a) => {
                let m = a.muted.clone();
                (Some(a), Some(m))
            }
            None => (None, None),
        }
    };

    // terminal setup
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let area = area_key(width, height);

    'outer: loop {
    // Welcome menu loop
    let mut menu_selected: usize = 0;
    // state: 0 menu, 1 highscores view
    'menu: loop {
        terminal.draw(|f| {
            let size = f.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(8),
                    Constraint::Min(0),
                ])
                .split(size);
            let title = Paragraph::new("🎮  BomberBro  🎮")
                .style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center);
            f.render_widget(title, chunks[0]);

            let items = ["New Game", "Gamepad Remapping", "High Scores", "Quit"];
            let mut text = String::new();
            for (i, it) in items.iter().enumerate() {
                if i == menu_selected {
                    text.push_str(&format!("  > {}\n", it));
                } else {
                    text.push_str(&format!("    {}\n", it));
                }
            }
            let menu = Paragraph::new(text).style(Style::default().fg(Color::White));
            f.render_widget(menu, chunks[1]);

            let hint = Paragraph::new("↑/↓ select   Enter confirm   Q quit")
                .style(Style::default().fg(Color::Gray))
                .alignment(Alignment::Center);
            f.render_widget(hint, chunks[2]);
        })?;

        if event::poll(Duration::from_millis(33))? {
            while event::poll(Duration::from_millis(0)).unwrap_or(false) {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        match key.code {
                            KeyCode::Up | KeyCode::Char('k') => {
                                if menu_selected == 0 {
                                    menu_selected = 3;
                                } else {
                                    menu_selected -= 1;
                                }
                            }
                            KeyCode::Down | KeyCode::Char('j') => {
                                menu_selected = (menu_selected + 1) % 4;
                            }
                            KeyCode::Enter | KeyCode::Char(' ') => match menu_selected {
                                0 => break 'menu,
                                1 => {
                                    // remap
                                    // leave terminal for prompts
                                    disable_raw_mode()?;
                                    execute!(
                                        terminal.backend_mut(),
                                        LeaveAlternateScreen,
                                        DisableMouseCapture
                                    )?;
                                    terminal.show_cursor()?;
                                    if let (Some(g), Some(id)) = (gilrs.as_mut(), gamepad_id) {
                                        mapping = Some(run_mapping_prompt(g, id, &sp));
                                    } else {
                                        println!("No gamepad connected.");
                                        let _ = io::stdout().flush();
                                    }
                                    // re-enter
                                    enable_raw_mode()?;
                                    let mut stdout = io::stdout();
                                    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
                                    let backend = CrosstermBackend::new(stdout);
                                    terminal = Terminal::new(backend)?;
                                }
                                2 => {
                                    // high scores screen
                                    loop {
                                        let scores = load_high_scores(area);
                                        terminal.draw(|f| {
                                            let size = f.area();
                                            let lines: Vec<String> = {
                                                let mut v = Vec::new();
                                                v.push(format!("High Scores (area {})", area));
                                                v.push(String::new());
                                                if scores.is_empty() {
                                                    v.push("No high scores yet.".to_string());
                                                } else {
                                                    for (i, (n, s)) in scores.iter().enumerate() {
                                                        v.push(format!("{:>2}. {:<20} {}", i + 1, n, s));
                                                    }
                                                }
                                                v.push(String::new());
                                                v.push("Press any key to return".to_string());
                                                v
                                            };
                                            let p = Paragraph::new(lines.join("\n"))
                                                .style(Style::default().fg(Color::White));
                                            f.render_widget(p, size);
                                        })?;
                                        if event::poll(Duration::from_millis(100)).unwrap_or(false) {
                                            while event::poll(Duration::from_millis(0)).unwrap_or(false) {
                                                if let Event::Key(k) = event::read()? {
                                                    if k.kind == KeyEventKind::Press {
                                                        break;
                                                    }
                                                }
                                            }
                                            break;
                                        }
                                    }
                                }
                                3 => {
                                    // quit
                                    drop(audio);
                                    disable_raw_mode()?;
                                    execute!(
                                        terminal.backend_mut(),
                                        LeaveAlternateScreen,
                                        DisableMouseCapture
                                    )?;
                                    terminal.show_cursor()?;
                                    return Ok(());
                                }
                                _ => {}
                            },
                            KeyCode::Char('q') | KeyCode::Char('Q') => {
                                drop(audio);
                                disable_raw_mode()?;
                                execute!(
                                    terminal.backend_mut(),
                                    LeaveAlternateScreen,
                                    DisableMouseCapture
                                )?;
                                terminal.show_cursor()?;
                                return Ok(());
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    let mut game = Game::new(width, height, start_level, timer_base, timer_ratio);
    let mut score_submitted = false;
    let tick_rate = Duration::from_millis(50);
    let render_rate = Duration::from_millis(33);
    let mut last_tick = Instant::now();
    let move_cooldown = Duration::from_millis(150);
    let mut last_move = Instant::now();
    let mut prev_bomb = false;
    let mut prev_detonate = false;
    let mut prev_pause = false;

    'game: loop {
        // record high score on game over
        if !score_submitted && game.game_over {
            save_high_score(area, &player_name, game.score);
            score_submitted = true;
        }

        if game.level_clear_pending {
            run_level_bonus(&mut terminal, &mut game);
            game.level_clear_pending = false;
            continue 'game;
        }

        if game.won {
            if !score_submitted {
                save_high_score(area, &player_name, game.score);
                score_submitted = true;
            }
            let end_score = game.score;
            let end_level = game.level;
            let high_scores = load_high_scores(area);

            disable_raw_mode()?;
            execute!(
                terminal.backend_mut(),
                LeaveAlternateScreen,
                DisableMouseCapture
            )?;
            terminal.show_cursor()?;

            ending::run(end_score, end_level, 0, &high_scores);

            enable_raw_mode()?;
            let mut stdout = io::stdout();
            execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
            let backend = CrosstermBackend::new(stdout);
            terminal = Terminal::new(backend)?;

            break 'game;
        }

        terminal.draw(|f| game.render(f))?;

        if event::poll(render_rate)? {
            while event::poll(Duration::from_millis(0)).unwrap_or(false) {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        match key.code {
                            KeyCode::Char('q') => {
                                drop(audio);
                                disable_raw_mode()?;
                                execute!(
                                    terminal.backend_mut(),
                                    LeaveAlternateScreen,
                                    DisableMouseCapture
                                )?;
                                terminal.show_cursor()?;
                                return Ok(());
                            }
                            KeyCode::Char('m') => {
                                if let Some(muted) = &audio_muted {
                                    let cur = muted.load(Ordering::Relaxed);
                                    muted.store(!cur, Ordering::Relaxed);
                                }
                            }
                            KeyCode::Char('r') if game.game_over || game.won => {
                                game = Game::new(
                                    width,
                                    height,
                                    game.start_level,
                                    game.timer_base,
                                    game.timer_ratio,
                                );
                                score_submitted = false;
                            }
                            KeyCode::Up | KeyCode::Char('w') => game.move_player(0, -1),
                            KeyCode::Down | KeyCode::Char('s') => game.move_player(0, 1),
                            KeyCode::Left | KeyCode::Char('a') => game.move_player(-1, 0),
                            KeyCode::Right | KeyCode::Char('d') => game.move_player(1, 0),
                            KeyCode::Char(' ') => game.place_bomb(),
                            KeyCode::Char('p') | KeyCode::Char('P') | KeyCode::Esc => {
                                game.toggle_pause()
                            }
                            KeyCode::Modifier(event::ModifierKeyCode::LeftShift)
                            | KeyCode::Modifier(event::ModifierKeyCode::RightShift) => {
                                if game.detonate() {
                                    game.update();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        if let (Some(g), Some(id), Some(m)) =
            (gilrs.as_mut(), gamepad_id, mapping.as_ref())
        {
            while let Some(_) = g.next_event() {}
            let gp = g.gamepad(id);
            {
                let held_up = gp.is_pressed(m.up);
                let held_down = gp.is_pressed(m.down);
                let held_left = gp.is_pressed(m.left);
                let held_right = gp.is_pressed(m.right);
                let held_bomb = gp.is_pressed(m.bomb);
                let held_detonate = gp.is_pressed(m.detonate);
                let held_pause = gp.is_pressed(m.pause);

                if !game.is_frozen() && !game.is_dying() && last_move.elapsed() >= move_cooldown {
                    let mut moved = false;
                    if held_up {
                        game.move_player(0, -1);
                        moved = true;
                    } else if held_down {
                        game.move_player(0, 1);
                        moved = true;
                    } else if held_left {
                        game.move_player(-1, 0);
                        moved = true;
                    } else if held_right {
                        game.move_player(1, 0);
                        moved = true;
                    }
                    if moved {
                        last_move = Instant::now();
                    }
                }

                if held_bomb && !prev_bomb && !game.is_frozen() && !game.is_dying() {
                    game.place_bomb();
                }
                prev_bomb = held_bomb;

                if held_detonate && !prev_detonate && !game.is_frozen() && !game.is_dying() {
                    if game.detonate() {
                        game.update();
                    }
                }
                prev_detonate = held_detonate;

                if held_pause && !prev_pause && !game.game_over && !game.won {
                    game.toggle_pause();
                }
                prev_pause = held_pause;
            }
        }

        if last_tick.elapsed() >= tick_rate {
            game.update();
            last_tick = Instant::now();
        }

        if let Some(a) = &audio {
            for s in game.drain_sounds() {
                a.play(s);
            }
        }
    }
    continue 'outer;
    }
    return Ok(());
}