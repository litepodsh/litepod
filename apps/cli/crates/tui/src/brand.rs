use crate::render::{accent, base, color, dialog_style};
use litepod_client::settings::theme;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event,
    layout::{Constraint::Max, Rect},
    style::{Color, Stylize},
    text::Line,
    widgets::{Block, Clear, Paragraph},
};
use std::{
    io,
    time::{Duration, Instant},
};

const LOGO: [&str; 3] = [
    "█    █ ▀▀█▀▀ █▀▀▀ █▀▀▄ ▄▀▀▄ █▀▀▄",
    "█    █   █   █▀▀  █▄▄▀ █  █ █  █",
    "█▄▄▄ █   █   █▄▄▄ █    ▀▄▄▀ █▄▄▀",
];

pub fn dots(frame: &mut Frame, area: Rect) {
    let pattern = "·   ".repeat(area.width.div_ceil(4) as usize);
    for row in area.rows() {
        frame.render_widget(Line::from(pattern.as_str()).dim(), row);
    }
}

pub fn floating(frame: &mut Frame, area: Rect, width: u16, height: u16) -> Rect {
    let logo = area.height >= height + 4 && area.width >= 40;
    let mut rect = area.centered(Max(width), Max(height + if logo { 4 } else { 0 }));
    dots(frame, area);
    frame.render_widget(Clear, rect);
    frame.render_widget(Block::new().style(dialog_style()), rect);
    if logo {
        frame.render_widget(
            Paragraph::new(LOGO.join("\n")).centered().fg(accent()),
            rect,
        );
        rect.y += 4;
        rect.height -= 4;
    }
    rect
}

// Same 120-unit grid and scattered pixel order as the web update overlay.
pub(super) fn splash(frame: &mut Frame, progress: f64) {
    base(frame);
    let area = frame.area();
    let light = theme() == "light";
    let ground = if light { 250 } else { 10 };
    let grid = if light { 239 } else { 26 };
    frame.render_widget(
        Block::new()
            .bg(color(Color::Rgb(ground, ground, ground)))
            .fg(color(Color::Rgb(grid, grid, grid))),
        area,
    );
    dots(frame, area);
    let n = (area.width / 2).min(area.height.saturating_sub(3)).min(24);
    if n < 8 {
        return;
    }
    let rect = area.centered(Max(2 * n), Max(n + 2));
    let (sin, cos) = 24_f64.to_radians().sin_cos();
    let orange = accent();
    let mono = orange == Color::Reset;
    for j in 0..n {
        for i in 0..n {
            let x = (i as f64 + 0.5) * 120.0 / n as f64 - 60.0;
            let y = (j as f64 + 0.5) * 120.0 / n as f64 - 60.0;
            if (x.abs() - 24.).max(0.).hypot((y.abs() - 24.).max(0.)) > 26. {
                continue;
            }
            let rx = x * cos - y * sin;
            let ry = x * sin + y * cos;
            let pill = (rx.abs() - 8.).max(0.).hypot(ry) <= 18.;
            let k = ((i as f64 * 127.1 + j as f64 * 311.7).sin() * 43758.5453).rem_euclid(1.);
            let age = progress - k * 0.55;
            let alpha = (age / 0.1)
                .min((0.87 + k * 0.13 - progress) / 0.14)
                .clamp(0., 1.);
            if alpha <= 0. {
                continue;
            }
            let tile = Rect::new(rect.x + i * 2, rect.y + j, 2, 1);
            let fade = |v: u8| (ground as f64 + (v as f64 - ground as f64) * alpha).round() as u8;
            let paint = match (mono, pill, orange) {
                (true, _, _) => Color::Reset,
                (_, true, _) => Color::Rgb(fade(255), fade(255), fade(255)),
                (_, _, Color::Rgb(r, g, b)) => Color::Rgb(fade(r), fade(g), fade(b)),
                _ => orange,
            };
            let symbol = if mono && pill {
                "  "
            } else if mono && alpha < 0.5 {
                "░░"
            } else {
                "██"
            };
            frame.render_widget(symbol.fg(paint).not_dim(), tile);
        }
    }
    let label = Rect::new(rect.x, rect.bottom() - 2, rect.width, 1);
    frame.render_widget(
        Line::from("l i t e p o d")
            .centered()
            .fg(orange)
            .not_dim()
            .bold(),
        label,
    );
}

pub fn start(terminal: &mut DefaultTerminal) -> io::Result<()> {
    let duration = Duration::from_millis(1450);
    let start = Instant::now();
    while start.elapsed() < duration {
        let progress = start.elapsed().div_duration_f64(duration);
        terminal.draw(|frame| splash(frame, progress))?;
        // Leave the first key queued for the login or organization screen.
        if event::poll(Duration::from_millis(33))? {
            break;
        }
    }
    Ok(())
}
