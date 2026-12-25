use super::{View, accent, clean, color, memory, panel, t, tone};
use litepod_client::settings::theme;
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Color, Stylize},
    text::Line,
    widgets::{Block, LineGauge},
};

impl View {
    pub(super) fn dashboard(
        &self,
        frame: &mut Frame,
        area: Rect,
        visible: &[usize],
        selected: Option<usize>,
    ) -> Rect {
        if area.width < 58 || area.height < 12 || visible.is_empty() {
            return area;
        }
        let [meters, rest] = Layout::vertical([Length(3), Min(1)]).areas(area);
        let [cpu, ram, apps] = Layout::horizontal([Fill(1); 3]).areas(meters);
        let mut usage = None;
        let mut running = 0;
        let mut tiles = Vec::new();
        for &i in visible {
            let app = &self.data.apps[i];
            running += usize::from(matches!(
                app.status.as_str(),
                "running" | "ready" | "up" | "deployed" | "healthy"
            ));
            if let Some(stats) = self.data.stats.get(&app.application.id) {
                if let Some(value) = stats.cpu_percent {
                    *usage.get_or_insert(0.0) += value;
                }
                if let Some(bytes) = stats.mem_usage_bytes {
                    tiles.push((i, bytes));
                }
            }
        }
        let total = tiles.iter().map(|(_, n)| *n as f64).sum::<f64>();
        let gauge = |frame: &mut Frame, area: Rect, title: String, value: f64, tint: Color| {
            let inside = panel(frame, area, Line::from(title).bold(), false);
            frame.render_widget(
                LineGauge::default()
                    .label("")
                    .ratio(value.clamp(0., 1.))
                    .filled_style(tint)
                    .unfilled_style(ratatui::style::Style::new().dim()),
                inside,
            );
        };
        let label = usage.map_or("—".into(), |v: f64| format!("{v:.1}%"));
        gauge(
            frame,
            cpu,
            format!(" CPU  {label} "),
            usage.unwrap_or_default() / 100.,
            accent(),
        );
        gauge(
            frame,
            apps,
            format!(" Apps  {running}/{} ", visible.len()),
            running as f64 / visible.len() as f64,
            tone(Color::Green),
        );
        let value = memory((!tiles.is_empty()).then_some(total as u64));
        let bar = panel(
            frame,
            ram,
            Line::from(format!(
                " RAM  {value}  ·  {}/{} ",
                tiles.len(),
                visible.len()
            ))
            .bold(),
            false,
        );
        tiles.retain(|(_, bytes)| *bytes > 0);
        if tiles.is_empty() {
            return rest;
        }
        tiles.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
        let mut blocks = tiles
            .iter()
            .take(5)
            .map(|&(i, n)| {
                (
                    clean(&self.data.apps[i].application.name),
                    n as f64,
                    selected == Some(i),
                )
            })
            .collect::<Vec<_>>();
        if tiles.len() > 5 {
            let others = &tiles[5..];
            blocks.push((
                t("others").into(),
                others.iter().map(|(_, n)| *n as f64).sum(),
                others.iter().any(|&(i, _)| Some(i) == selected),
            ));
        }
        let light = theme() == "light";
        let tint = |i: usize, chosen: bool| {
            if chosen {
                accent()
            } else {
                match i {
                    0 => color(if light {
                        Color::Rgb(43, 95, 107)
                    } else {
                        Color::Rgb(111, 182, 196)
                    }),
                    1 => tone(Color::Green),
                    2 => tone(Color::Yellow),
                    4 => color(if light {
                        Color::Rgb(15, 15, 15)
                    } else {
                        Color::Rgb(255, 255, 255)
                    }),
                    _ => color(if light {
                        Color::Rgb(94, 94, 94)
                    } else {
                        Color::Rgb(176, 176, 176)
                    }),
                }
            }
        };
        let mut cursor = bar.x;
        let mut sum = 0.;
        for (i, (_, n, chosen)) in blocks.iter().enumerate() {
            sum += n;
            let end = bar.x + (sum / total * bar.width as f64).round() as u16;
            frame.render_widget(
                "━".repeat((end - cursor) as usize).fg(tint(i, *chosen)),
                Rect::new(cursor, bar.y, end - cursor, 1),
            );
            cursor = end;
        }
        if rest.height < 14 {
            return rest;
        }
        let height = (rest.height / 3).clamp(7, 11);
        let [table, map] = Layout::vertical([Min(1), Length(height)]).areas(rest);
        let map = panel(
            frame,
            map,
            Line::from(format!(" {}  ·  {} ", t("ram_map"), t("applications"))).bold(),
            false,
        );
        // Keep the largest two apps above the smaller tiles and reserve space for labels.
        let split = blocks.len().min(2);
        let top = blocks[..split].iter().map(|b| b.1).sum::<f64>();
        let h = if split == blocks.len() {
            map.height
        } else {
            ((map.height - 1) as f64 * top / total)
                .round()
                .clamp(2., (map.height - 3) as f64) as u16
        };
        let mut row = Rect::new(map.x, map.y, map.width, h);
        let mut remaining = top;
        for (i, (name, n, chosen)) in blocks.iter().enumerate() {
            if i == split {
                row = Rect::new(map.x, map.y + h + 1, map.width, map.height - h - 1);
                remaining = total - top;
            }
            let after = if i < split { split } else { blocks.len() } - i - 1;
            let width = if after == 0 {
                row.width
            } else {
                ((row.width as f64 * n / remaining).round() as u16)
                    .clamp(9, row.width - after as u16 * 10)
            };
            let tile = Rect::new(row.x, row.y, width, row.height);
            let bg = tint(i, *chosen);
            let fg = color(if light {
                Color::Rgb(255, 255, 255)
            } else {
                Color::Rgb(20, 7, 0)
            });
            frame.render_widget(Block::new().bg(bg).fg(fg), tile);
            let y = tile.y + (tile.height - 2) / 2;
            let marker = if *chosen { "◆ " } else { " " };
            frame.render_widget(
                format!("{marker}{name}").bold(),
                Rect::new(tile.x, y, width, 1),
            );
            frame.render_widget(
                format!(" {}", memory(Some(*n as u64))),
                Rect::new(tile.x, y + 1, width, 1),
            );
            if after > 0 {
                row.x += width + 1;
                row.width -= width + 1;
                remaining -= n;
            }
        }
        table
    }
}
