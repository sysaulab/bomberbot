use std::{
    io,
    time::{Duration, Instant},
};

use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame, Terminal,
};

struct ParadeState {
    frame: u64,
    score: u32,
    level: u32,
    lives: u32,
    high_scores: Vec<(String, u32)>,
}

impl ParadeState {
    fn new(score: u32, level: u32, lives: u32, high_scores: Vec<(String, u32)>) -> Self {
        Self {
            frame: 0,
            score,
            level,
            lives,
            high_scores,
        }
    }
}

/// Simple deterministic hash for confetti & sparkler positions
fn hash_u64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^= x >> 33;
    x
}

fn draw_char(buf: &mut [Vec<(char, Style)>], x: isize, y: isize, ch: char, style: Style) {
    if y < 0 || x < 0 {
        return;
    }
    let y = y as usize;
    let x = x as usize;
    if y < buf.len() && x < buf[y].len() {
        buf[y][x] = (ch, style);
    }
}

fn draw_str(buf: &mut [Vec<(char, Style)>], x: isize, y: isize, s: &str, style: Style) {
    for (i, ch) in s.chars().enumerate() {
        draw_char(buf, x + i as isize, y, ch, style);
    }
}

fn render_victory_parade(f: &mut Frame, state: &ParadeState) {
    let area = f.area();
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(Span::styled(
            " ★ VICTORY PARADE ★ ",
            Style::default()
                .fg(Color::LightYellow)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if inner.width < 20 || inner.height < 14 {
        let msg = Paragraph::new("Terminal too small — resize to view the Victory Parade!");
        f.render_widget(msg, inner);
        return;
    }

    let w = inner.width as usize;
    let h = inner.height as usize;
    let frame = state.frame;

    let mut canvas = vec![vec![(' ', Style::default()); w]; h];

    // -----------------------------------------------------------------------
    // 1) Falling multi-color confetti across the sky
    // -----------------------------------------------------------------------
    let confetti_glyphs = ['*', '+', '.', '·', '✦', 'o', '~'];
    let confetti_colors = [
        Color::LightRed,
        Color::LightYellow,
        Color::LightGreen,
        Color::LightCyan,
        Color::LightMagenta,
        Color::White,
    ];
    let confetti_count = (w * h / 28).max(16);
    for idx in 0..confetti_count as u64 {
        let seed = hash_u64(idx.wrapping_mul(977) + 13);
        let speed = 1 + (seed % 2);
        let sway = (((frame / 4 + idx) % 4) as isize) - 1;
        let cx = ((seed as usize + (idx as usize * 7)) % w) as isize + sway;
        let cy = (((seed >> 8) as u64 + frame * speed) % (h.saturating_sub(3).max(1) as u64)) as isize;
        let glyph = confetti_glyphs[(seed as usize) % confetti_glyphs.len()];
        let color = confetti_colors[((seed >> 4) as usize + (frame as usize / 8)) % confetti_colors.len()];
        draw_char(
            &mut canvas,
            cx,
            cy,
            glyph,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        );
    }

    // -----------------------------------------------------------------------
    // 2) Top ASCII Banner ("VICTORY!") with color wave
    // -----------------------------------------------------------------------
    let banner = [
        r"__     _____ ____ _____ ___  ______   ___",
        r"\ \   / /_ _/ ___|_   _/ _ \|  _ \ \ / / |",
        r" \ \ / / | | |     | || | | | |_) \ V /| |",
        r"  \ V /  | | |___  | || |_| |  _ < | | |_|",
        r"   \_/  |___\____| |_| \___/|_| \_\|_| (_)",
    ];
    let banner_w = banner[0].chars().count() as isize;
    let banner_x = ((w as isize) - banner_w) / 2;
    let banner_y = 1isize;
    let wave_palette = [
        Color::LightYellow,
        Color::Yellow,
        Color::LightRed,
        Color::LightMagenta,
        Color::LightCyan,
        Color::LightGreen,
    ];

    for (row_idx, line) in banner.iter().enumerate() {
        for (col_idx, ch) in line.chars().enumerate() {
            if ch != ' ' {
                let c_idx = (col_idx / 3 + row_idx + (frame as usize / 2)) % wave_palette.len();
                draw_char(
                    &mut canvas,
                    banner_x + col_idx as isize,
                    banner_y + row_idx as isize,
                    ch,
                    Style::default()
                        .fg(wave_palette[c_idx])
                        .add_modifier(Modifier::BOLD),
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // 3) Ground stage & Giant Trophy on the right side
    // -----------------------------------------------------------------------
    let ground_y = (h.saturating_sub(4)) as isize;
    for x in 0..w as isize {
        let tile = if (x as u64 + frame / 3) % 2 == 0 {
            '═'
        } else {
            '─'
        };
        draw_char(
            &mut canvas,
            x,
            ground_y,
            tile,
            Style::default().fg(Color::DarkGray),
        );
    }

    let trophy = [
        r"  ___________  ",
        r" '._==_==_=_.' ",
        r" .-\:      /-. ",
        r"| (|:.     |) |",
        r" '-|:.     |-' ",
        r"   \::.    /   ",
        r"    '::. .'    ",
        r"      ) (      ",
        r"    _.' '._    ",
        r"   `'`   ",
    ];
    let trophy_w = 15isize;
    let trophy_x = (w as isize - trophy_w - 4).max(banner_x + banner_w - 6);
    let trophy_y = ground_y - trophy.len() as isize;

    if trophy_x > 24 && trophy_y > banner_y + 4 {
        let shimmer = if (frame / 4) % 2 == 0 {
            Color::LightYellow
        } else {
            Color::Yellow
        };
        for (r, line) in trophy.iter().enumerate() {
            draw_str(
                &mut canvas,
                trophy_x,
                trophy_y + r as isize,
                line,
                Style::default().fg(shimmer).add_modifier(Modifier::BOLD),
            );
        }
        // Sparkles around the trophy cup
        let spark_offsets = [(-1isize, 1isize), (15, 2), (2, -1), (12, 0)];
        for (i, (dx, dy)) in spark_offsets.iter().enumerate() {
            if ((frame as usize + i * 3) / 3) % 2 == 0 {
                draw_char(
                    &mut canvas,
                    trophy_x + dx,
                    trophy_y + dy,
                    '✦',
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // 4) Victory Walk: Player marches in, stops before trophy, waves sparkler!
    // -----------------------------------------------------------------------
    let stop_x = (trophy_x - 10).max(w as isize / 2);
    let walk_x = (-6 + (frame as isize / 2)).min(stop_x);
    let arrived = walk_x >= stop_x;
    let bounce = if arrived {
        if (frame / 3) % 2 == 0 { -1 } else { 0 }
    } else if (frame / 2) % 2 == 0 {
        -1
    } else {
        0
    };
    let py = ground_y - 3 + bounce;

    let hero_sprite = if arrived {
        // Cheering arms up with sparkler!
        [
            r" \o/ ",
            r"  |  ",
            r" / \ ",
        ]
    } else if (frame / 2) % 2 == 0 {
        [
            r"  o  ",
            r" /|\ ",
            r" / \ ",
        ]
    } else {
        [
            r"  o  ",
            r" <|> ",
            r"  |  ",
        ]
    };

    for (r, line) in hero_sprite.iter().enumerate() {
        draw_str(
            &mut canvas,
            walk_x,
            py + r as isize,
            line,
            Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD),
        );
    }

    // Sparkler burst above player's hand once arrived
    if arrived {
        let spark_chars = ['*', '+', '✦', '·'];
        let sc = spark_chars[(frame as usize / 2) % spark_chars.len()];
        draw_char(
            &mut canvas,
            walk_x + 4,
            py - 1,
            sc,
            Style::default()
                .fg(Color::LightYellow)
                .add_modifier(Modifier::BOLD),
        );
    }

    // Trailing confetti trail behind the hero while walking
    for trail in 1..=6isize {
        let tx = walk_x - trail * 2;
        if tx >= 1 {
            let ty = ground_y - 1 - ((trail + frame as isize) % 2);
            let ch = if (trail + frame as isize) % 2 == 0 { '·' } else { '*' };
            let col = wave_palette[(trail as usize + frame as usize) % wave_palette.len()];
            draw_char(&mut canvas, tx, ty, ch, Style::default().fg(col));
        }
    }

    // -----------------------------------------------------------------------
    // 5) Defeated Enemies Parade (Critter, Zombie, Ghost fleeing/bouncing!)
    // -----------------------------------------------------------------------
    let cast: [(&str, &str, Color); 3] = [
        ("CRITTER", "(o_o)", Color::LightGreen),
        ("ZOMBIE", "[x_x]", Color::LightRed),
        ("GHOST", "~(°o°)~", Color::LightMagenta),
    ];

    for (idx, (label, sprite, color)) in cast.iter().enumerate() {
        let offset = (idx as isize) * 14;
        // Enemies scurry across ahead of the hero and loop off-screen right
        let ex = ((frame as isize) + offset) % (w as isize + 20) - 10;
        let hop = if ((frame as isize + idx as isize * 2) / 3) % 2 == 0 {
            -1
        } else {
            0
        };
        let ey = ground_y - 2 + hop;
        draw_str(
            &mut canvas,
            ex,
            ey,
            sprite,
            Style::default().fg(*color).add_modifier(Modifier::BOLD),
        );
        draw_str(
            &mut canvas,
            ex,
            ey + 1,
            label,
            Style::default().fg(Color::DarkGray),
        );
    }

    // -----------------------------------------------------------------------
    // 6) Final Stats & Controls Footer
    // -----------------------------------------------------------------------
    let stats = format!(
        "FINAL SCORE: {}   |   LEVELS CLEARED: {}   |   LIVES LEFT: {}",
        state.score, state.level, state.lives
    );
    let stats_x = ((w as isize) - stats.chars().count() as isize) / 2;
    draw_str(
        &mut canvas,
        stats_x,
        ground_y + 1,
        &stats,
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    );

    let hint = "Press any key to continue";
    let hint_x = ((w as isize) - hint.chars().count() as isize) / 2;
    draw_str(
        &mut canvas,
        hint_x,
        ground_y + 2,
        hint,
        Style::default().fg(Color::Gray),
    );

    // -----------------------------------------------------------------------
    // High scores panel (top-right)
    // -----------------------------------------------------------------------
    // Center the panel by its longest expected line.
    let panel_width = 24isize;
    let hs_x = ((w as isize) - panel_width).max(0) / 2;
    let mut hy = 7isize;
    let title = "HIGH SCORES";
    let title_x = hs_x + (panel_width - title.chars().count() as isize) / 2;
    draw_str(
        &mut canvas,
        title_x,
        hy,
        title,
        Style::default().fg(Color::LightYellow).add_modifier(Modifier::BOLD),
    );
    hy += 2;
    let mut matched = false;
    for (name, sc) in state.high_scores.iter().take(5) {
        let line = format!("{:<16} {:>6}", name, sc);
        let line_x = hs_x + (panel_width - line.chars().count() as isize) / 2;
        let color = if !matched && *sc == state.score {
            matched = true;
            Color::Yellow
        } else {
            Color::White
        };
        draw_str(
            &mut canvas,
            line_x,
            hy,
            &line,
            Style::default().fg(color),
        );
        hy += 1;
    }
    if state.high_scores.is_empty() {
        let line = "No scores yet";
        let line_x = hs_x + (panel_width - line.chars().count() as isize) / 2;
        draw_str(
            &mut canvas,
            line_x,
            hy,
            line,
            Style::default().fg(Color::Gray),
        );
    }

    // -----------------------------------------------------------------------
    // Convert character buffer to ratatui Lines
    // -----------------------------------------------------------------------
    let lines: Vec<Line> = canvas
        .into_iter()
        .map(|row| {
            let spans: Vec<Span> = row
                .into_iter()
                .map(|(ch, style)| Span::styled(ch.to_string(), style))
                .collect();
            Line::from(spans)
        })
        .collect();

    let paragraph = Paragraph::new(lines);
    f.render_widget(paragraph, Rect::new(inner.x, inner.y, inner.width, inner.height));
}

pub fn run(score: u32, level: u32, lives: u32, high_scores: &[(String, u32)]) {
    let _ = enable_raw_mode();
    let mut stdout = io::stdout();
    let _ = execute!(stdout, EnterAlternateScreen, EnableMouseCapture);
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = match Terminal::new(backend) {
        Ok(t) => t,
        Err(_) => return,
    };

    let mut state = ParadeState::new(score, level, lives, high_scores.to_vec());
    let frame_rate = Duration::from_millis(50); // 20 FPS animation
    let mut last_tick = Instant::now();

    loop {
        let _ = terminal.draw(|f| render_victory_parade(f, &state));

        if event::poll(Duration::from_millis(16)).unwrap_or(false) {
            if let Ok(Event::Key(key)) = event::read() {
                if key.kind == KeyEventKind::Press {
                    break;
                }
            }
        }

        if last_tick.elapsed() >= frame_rate {
            state.frame = state.frame.wrapping_add(1);
            last_tick = Instant::now();
        }
    }

    let _ = disable_raw_mode();
    let _ = execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    );
    let _ = terminal.show_cursor();
}
