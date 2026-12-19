use litepod_client::{settings::t, shell::SHELLS};
use std::time::{SystemTime, UNIX_EPOCH};

use litepod_client::{App, Operation, Run, settings::theme, web_url};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Margin, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, List, ListState, Paragraph, Wrap},
};

use crate::model::{Screen::*, View};

pub fn clean(s: &str) -> String {
    s.replace(char::is_control, " ")
}

fn color(value: Color) -> Color {
    if std::env::var_os("NO_COLOR").is_some() {
        Color::Reset
    } else {
        value
    }
}

pub fn base(frame: &mut Frame) {
    let (fg, bg) = match theme() {
        "light" => (Color::Rgb(29, 48, 65), Color::Rgb(244, 248, 251)),
        "dark" => (Color::Rgb(210, 225, 236), Color::Rgb(13, 20, 29)),
        _ => (Color::Reset, Color::Reset),
    };
    frame.render_widget(Block::new().fg(color(fg)).bg(color(bg)), frame.area());
}

pub fn accent() -> Color {
    color(match theme() {
        "dark" => Color::Rgb(77, 218, 193),
        "light" => Color::Rgb(0, 102, 96),
        _ => Color::Cyan,
    })
}

fn highlight() -> Style {
    if color(Color::Blue) == Color::Reset {
        return Style::new().bold().reversed();
    }
    let bg = match theme() {
        "light" => Color::Rgb(213, 237, 241),
        _ => Color::Rgb(28, 57, 66),
    };
    Style::new().bold().not_dim().bg(bg)
}

fn tone(color_name: Color) -> Color {
    color(match (theme(), color_name) {
        ("light", Color::Green) => Color::Rgb(0, 104, 65),
        ("light", Color::Yellow) => Color::Rgb(142, 77, 0),
        ("light", Color::Red) => Color::Rgb(178, 40, 62),
        ("dark", Color::Green) => Color::Rgb(97, 223, 155),
        ("dark", Color::Yellow) => Color::Rgb(255, 198, 99),
        ("dark", Color::Red) => Color::Rgb(255, 127, 142),
        _ => color_name,
    })
}

fn selected_text(line: Line<'static>, selected: bool) -> Line<'static> {
    if selected && theme() == "auto" && line.style.fg.is_none() {
        line.fg(color(Color::Rgb(224, 245, 249)))
    } else {
        line
    }
}

// Apply matches last so list selection and clickable links retain their own styling.
fn mark_matches(frame: &mut Frame, area: Rect, query: &str) {
    if query.is_empty() {
        return;
    }
    let query = query.to_lowercase();
    let style = if color(Color::Yellow) == Color::Reset {
        Style::new().bold().underlined()
    } else {
        Style::new()
            .bold()
            .not_dim()
            .fg(Color::Rgb(45, 32, 5))
            .bg(Color::Rgb(255, 210, 102))
    };
    for y in area.rows().map(|r| r.y) {
        let mut lower = String::new();
        let mut columns = Vec::new();
        for x in area.x..area.right() {
            let symbol = frame.buffer_mut()[(x, y)].symbol().to_lowercase();
            columns.extend(std::iter::repeat_n(x, symbol.len()));
            lower.push_str(&symbol);
        }
        for (i, _) in lower.match_indices(&query) {
            let x = columns[i];
            let end = columns[i + query.len() - 1];
            frame
                .buffer_mut()
                .set_style(Rect::new(x, y, end - x + 1, 1), style);
        }
    }
}

pub fn panel(frame: &mut Frame, area: Rect, label: Line, active: bool) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if active {
            Style::new().fg(accent())
        } else {
            Style::new().dim()
        })
        .title(label);
    let inside = block.inner(area).inner(Margin::new(1, 0));
    frame.render_widget(block, area);
    inside
}

fn shortcuts(keys: &str) -> Line<'static> {
    let mut parts = Vec::new();
    for item in keys.split("   ") {
        if let Some((key, label)) = item.split_once(' ') {
            parts.push(format!(" {key} ").fg(accent()).bold().reversed());
            parts.push(format!(" {label}  ").into());
        }
    }
    Line::from(parts)
}

fn status_label(s: &str, label: &str) -> Span<'static> {
    let (symbol, shade) = match s {
        "running" | "ready" | "up" | "succeeded" | "deployed" | "healthy" => ("●", Color::Green),
        "failed" | "error" | "unhealthy" => ("×", Color::Red),
        "pending" | "queued" | "deploying" | "building" => ("◌", Color::Yellow),
        _ => ("○", Color::Reset),
    };
    let label = format!("{symbol} {}", clean(label));
    if shade == Color::Reset {
        Span::raw(label)
    } else {
        label.fg(tone(shade))
    }
}

fn status(s: &str) -> Span<'static> {
    status_label(s, s)
}

fn age(timestamp: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let sec = now.saturating_sub(timestamp.max(0) as u64 / 1000);
    let elapsed = match sec {
        0..60 => format!("{sec} s"),
        60..3600 => format!("{} min", sec / 60),
        3600..86400 => format!("{} h", sec / 3600),
        _ => format!("{} d", sec / 86400),
    };
    if t("ago") == "ago" {
        format!("{elapsed} ago")
    } else {
        format!("{} {elapsed}", t("ago"))
    }
}

fn author(run: &Run) -> String {
    let name = run
        .actor
        .as_ref()
        .map(|actor| actor.name.as_str())
        .or(run.triggered_by.as_deref())
        .unwrap_or(t("no_author"));
    format!("{}{}", if run.from_cli { ">_ " } else { "" }, clean(name))
}

fn env(app: &App) -> Span<'static> {
    if app.environment.is_production {
        t("prod").fg(tone(Color::Yellow)).bold()
    } else {
        clean(&app.environment.name).dim()
    }
}

fn memory(bytes: Option<u64>) -> String {
    bytes.map_or_else(
        || "—".into(),
        |b| format!("{:.0} MiB", b as f64 / 1048576.0),
    )
}

impl View {
    fn metrics(&self, app: &App) -> Line<'static> {
        let id = &app.application.id;
        let Some(stats) = self.stats.get(id) else {
            return Line::from("CPU —    RAM —").dim();
        };
        let mut spans = vec!["CPU  ".dim()];
        if let Some(value) = stats.cpu_percent {
            let graph: String = self.cpu[id]
                .iter()
                .map(|n| ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((n / 12.5) as usize).min(7)])
                .collect();
            spans.push(format!("{value:.1}%  {graph}").fg(accent()));
        } else {
            spans.push("—".into());
        }
        spans.push("    RAM  ".dim());
        spans.push(memory(stats.mem_usage_bytes).into());
        if let Some(limit) = stats.mem_limit_bytes.filter(|b| *b > 0) {
            spans.push(format!(" / {}", memory(Some(limit))).dim());
        }
        Line::from(spans)
    }

    fn detail(&mut self, frame: &mut Frame, area: Rect, index: usize) {
        let app = &self.apps[index];
        let mut lines = vec![
            Line::from(vec![
                clean(&app.application.name).bold(),
                "   ".into(),
                env(app),
            ]),
            Line::from(format!(
                "{} / {}",
                clean(&app.project.name),
                clean(&app.environment.name)
            ))
            .dim(),
            Line::default(),
            Line::from(vec![
                status(&app.status),
                "   ".into(),
                app.containers
                    .as_ref()
                    .map(|c| format!("{}/{} {}", c.running, c.total, t("containers")))
                    .unwrap_or_default()
                    .into(),
            ]),
            self.metrics(app),
            Line::default(),
            Line::from(vec![
                t("last_deploy").dim(),
                app.deployed_at
                    .map(age)
                    .unwrap_or_else(|| "—".into())
                    .into(),
            ]),
            Line::from(vec!["ID   ".dim(), clean(&app.application.id).into()]),
            Line::default(),
            Line::from(t("domains")).bold(),
        ];
        if app.domains.is_empty() {
            lines.push(Line::from(t("empty_domains")).dim());
        }
        let consumed = lines.len() as u16;
        frame.render_widget(Paragraph::new(lines), area);
        for (idx, domain) in app.domains.iter().enumerate() {
            let y = area.y + consumed + idx as u16;
            if y >= area.bottom() {
                break;
            }
            let marker = if domain.is_primary { "◆ " } else { "· " };
            let url = clean(&domain.url);
            let rect = Rect::new(area.x, y, area.width, 1);
            let mut link = Span::raw(url.clone());
            if web_url(&domain.url).is_some() {
                let width = (link.width() as u16).min(area.width.saturating_sub(2));
                self.links.push((Rect::new(area.x + 2, y, width, 1), url));
                link = link.underlined().fg(accent());
            }
            frame.render_widget(Line::from(vec![marker.into(), link]), rect);
        }
    }

    fn row(&self, i: usize, width: u16) -> Line<'static> {
        match self.page.screen {
            Orgs => Line::from(clean(&self.orgs[i].name)),
            Apps => {
                let app = &self.apps[i];
                let mut spans = vec![format!("{:<19.18} ", clean(&app.application.name)).bold()];
                if width >= 58 {
                    spans.push(format!("{:<12.11} ", clean(&app.project.name)).into());
                }
                spans.extend([env(app), "   ".into(), status(&app.status)]);
                Line::from(spans)
            }
            Containers => {
                let c = &self.containers[i];
                Line::from(vec![
                    "● ".fg(tone(Color::Green)),
                    clean(&c.container_name).bold(),
                    format!("   {}", clean(c.service.as_deref().unwrap_or_default())).dim(),
                ])
            }
            History => {
                let run = &self.runs[i];
                Line::from(vec![
                    format!("{:<12}", age(run.started_at)).dim(),
                    status(&run.status),
                    format!("   {}   ", author(run)).bold(),
                    clean(run.branch.as_deref().unwrap_or("")).fg(accent()),
                    format!("  {}", clean(run.commit_message.as_deref().unwrap_or(""))).into(),
                ])
            }
            BuildLog | Runtime => {
                let item = &self.logs[i];
                let prefix = item
                    .ts
                    .as_deref()
                    .and_then(|ts| ts.get(11..19))
                    .or(item.level.as_deref())
                    .unwrap_or("");
                let line = format!("{prefix:8}  {}", item.text);
                let value: String = line.chars().skip(self.page.horizontal.into()).collect();
                let line = Line::from(clean(&value));
                let level = item.level.as_deref().unwrap_or_else(|| {
                    item.text
                        .trim_start_matches('[')
                        .split([' ', ']', ':'])
                        .next()
                        .unwrap_or_default()
                });
                match level.to_ascii_lowercase().as_str() {
                    "fatal" | "error" | "err" | "panic" => line.fg(tone(Color::Red)),
                    "warn" | "warning" => line.fg(tone(Color::Yellow)),
                    "debug" | "trace" => line.dim(),
                    "success" | "ok" => line.fg(tone(Color::Green)),
                    _ => line,
                }
            }
            Detail => unreachable!(),
        }
    }

    fn draw_palette(&self, frame: &mut Frame, query: &str) -> (Rect, usize) {
        let area = frame.area();
        let rect = area.inner(Margin::new(2, 1)).centered(Max(66), Max(16));
        if rect.is_empty() {
            return (Rect::default(), 0);
        }
        let light = theme() == "light";
        let background = color(if light {
            Color::Rgb(255, 255, 255)
        } else {
            Color::Rgb(20, 30, 43)
        });
        let foreground = color(if light {
            Color::Rgb(25, 42, 62)
        } else {
            Color::Rgb(223, 232, 242)
        });
        let shadow = Rect::new(rect.x + 2, rect.y + 1, rect.width, rect.height).intersection(area);
        frame.buffer_mut().set_style(area, Style::new().dim());
        frame.render_widget(Clear, shadow);
        frame.render_widget(
            Block::new().bg(color(if light {
                Color::Rgb(151, 165, 177)
            } else {
                Color::Rgb(4, 8, 14)
            })),
            shadow,
        );
        frame.render_widget(Clear, rect);
        frame.render_widget(Block::new().bg(background).fg(foreground), rect);
        let inside = panel(frame, rect, Line::from(t("actions")).bold(), true);
        let [search, divider, list, footer] =
            Layout::vertical([Length(1), Length(1), Min(1), Length(1)]).areas(inside);
        frame.render_widget(
            Line::from(vec!["› ".fg(accent()).bold(), format!("{query}▏").into()]),
            search,
        );
        frame.render_widget(
            Line::from("─".repeat(divider.width as usize)).dim(),
            divider,
        );
        let commands = self.commands();
        if commands.is_empty() {
            frame.render_widget(
                Paragraph::new(t("no_match")).wrap(Wrap { trim: true }),
                list,
            );
        } else {
            let rows = commands.iter().map(|(_, label)| {
                let key = label.split_whitespace().next().unwrap_or_default();
                Line::from(vec![key.fg(accent()).bold(), label[key.len()..].into()])
            });
            let menu = List::new(rows)
                .highlight_symbol("› ")
                .highlight_style(highlight());
            frame.render_stateful_widget(
                menu,
                list,
                &mut ListState::default().with_selected(Some(self.command)),
            );
            mark_matches(frame, list, query);
        }
        frame.render_widget(Line::from(t("search_keys")).dim(), footer);
        (list, commands.len())
    }

    pub fn draw(&mut self, frame: &mut Frame, host: &str, phase: usize) -> (Rect, usize) {
        let accent = accent();
        base(frame);
        self.links.clear();
        let area = frame.area().inner(Margin::new(1, 0));
        let [header, _, mut body, info, footer] =
            Layout::vertical([Length(1), Length(1), Min(1), Length(2), Length(1)]).areas(area);
        let screen = self.page.screen;
        let brand = " ◆ litepod ";
        let mut path = vec![
            brand.fg(accent).reversed().bold(),
            "  ".into(),
            host.underlined(),
        ];
        if screen != Orgs {
            path.extend(["   /   ".dim(), clean(&self.orgs[self.org].name).into()]);
        }
        let preferences = Line::from(format!("{} · {} ", t("preferences"), theme())).dim();
        let location = Line::from(path);
        if location.width() + preferences.width() + 2 <= header.width as usize {
            frame.render_widget(preferences.right_aligned(), header);
        }
        frame.render_widget(location, header);
        if self.writing {
            frame.render_widget(Line::from(t("sending")).bold(), body);
            return (Rect::default(), 0);
        }
        if let Some(confirm) = &self.confirm {
            let app = &confirm.app;
            let dialog = panel(frame, body, Line::from(t("confirm")).bold(), true);
            let mut lines = vec![
                Line::from(confirm.warning).fg(tone(Color::Yellow)).bold(),
                Line::default(),
                Line::from(clean(&self.orgs[self.org].name)),
                Line::from(vec![
                    format!(
                        "{} / {}   ",
                        clean(&app.project.name),
                        clean(&app.environment.name)
                    )
                    .into(),
                    env(app),
                ]),
                Line::from(format!("ID   {}", clean(&app.application.id))).dim(),
            ];
            if let Operation::Rollback(id) = &confirm.op {
                lines.push(Line::from(format!("↶ {}", clean(id))));
            }
            lines.extend([
                Line::default(),
                Line::from(t("type_name")),
                Line::from(clean(&app.application.name)).fg(accent).bold(),
                Line::from(format!("› {}▏", confirm.input)).bold(),
            ]);
            frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), dialog);
            frame.render_widget(shortcuts(t("confirm_keys")), footer);
            return (Rect::default(), 0);
        }
        self.links.push((
            Rect::new(
                header.x + Line::from(brand).width() as u16 + 2,
                header.y,
                host.len() as u16,
                1,
            ),
            host.to_owned(),
        ));
        let (label, hints) = match screen {
            Orgs => (t("organizations"), t("org_keys")),
            Apps => (t("applications"), t("app_keys")),
            Detail => (t("summary"), t("detail_keys")),
            Containers => (t("shell_title"), t("shell_keys")),
            History => (t("deployments"), t("run_keys")),
            BuildLog => (t("run"), t("log_keys")),
            Runtime => (t("runtime"), t("log_keys")),
        };
        let mut heading = vec![" ".into(), label.fg(accent).bold(), " ".into()];
        if screen == Apps || screen == Orgs || screen == History {
            heading.push(format!(" {} ", self.visible().len()).dim());
        }
        if !matches!(screen, Orgs | Apps) {
            let app = &self.apps[self.app];
            heading.extend([
                "   /   ".dim(),
                clean(&app.application.name).bold(),
                "   ".into(),
                env(app),
            ]);
        }
        if screen == Containers {
            heading.push(format!("   ‹ {} › ", SHELLS[self.shell]).fg(accent).bold());
        }
        if self.log_screen() {
            heading.push(if self.page.paused {
                t("paused").fg(tone(Color::Yellow))
            } else if screen == Runtime
                || self
                    .build
                    .as_ref()
                    .is_some_and(|b| b.run.duration_ms.is_none())
            {
                t("interval").dim()
            } else if self.build.is_none() {
                "".into()
            } else {
                t("finished").dim()
            });
        }
        if !self.jobs.is_empty() {
            heading.push(
                format!(
                    "   {}",
                    ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"][phase % 10]
                )
                .fg(accent),
            );
        }
        let mut preview = None;
        if screen == Apps && body.width >= 108 && self.selected().is_some() {
            let [left, right] = Layout::horizontal([Min(58), Length(49)]).areas(body);
            body = left;
            preview = Some(panel(frame, right, Line::from(t("side")).bold(), false));
        }
        body = panel(frame, body, Line::from(heading), true);
        let hints = if self.searching {
            t("filter_keys")
        } else if area.width < 60 {
            ""
        } else {
            hints
        };
        let mut keys = shortcuts(hints);
        let tail = shortcuts(t("general_keys"));
        if keys.width() + tail.width() > area.width as usize {
            let first = hints.split("   ").next().unwrap_or_default();
            keys = if matches!(screen, Apps | Detail) && !self.searching {
                shortcuts(&format!("{first}   e shell"))
            } else {
                shortcuts(first)
            };
            if keys.width() + tail.width() > area.width as usize {
                keys = tail;
            } else {
                keys.spans.extend(tail.spans);
            }
        } else {
            keys.spans.extend(tail.spans);
        }
        frame.render_widget(keys, footer);
        if self.searching || !self.page.query.is_empty() {
            let [search, rest] = Layout::vertical([Length(2), Min(1)]).areas(body);
            body = rest;
            frame.render_widget(
                Line::from(format!(
                    "/ {}{}",
                    self.page.query,
                    if self.searching { "▏" } else { "" }
                ))
                .fg(accent),
                search,
            );
        }
        let visible = self.visible();
        let selected = self
            .page
            .selection
            .selected()
            .and_then(|pos| visible.get(pos).copied());
        let mut note = Line::default();
        if screen == Detail {
            self.detail(frame, body, self.app);
        } else {
            if screen == BuildLog
                && let Some(build) = &self.build
            {
                let [summary, steps, rest] =
                    Layout::vertical([Length(1), Length(2), Min(1)]).areas(body);
                body = rest;
                frame.render_widget(
                    Line::from(vec![
                        status(&build.run.status),
                        format!("   {}   {}", author(&build.run), clean(&build.run.id)).into(),
                    ]),
                    summary,
                );
                let items = build
                    .steps
                    .iter()
                    .map(|step| status_label(&step.status, &format!("{}  ", step.name)))
                    .collect::<Vec<_>>();
                frame.render_widget(
                    Paragraph::new(Line::from(items)).wrap(Wrap { trim: false }),
                    steps,
                );
                if let Some(err) = &build.run.last_error {
                    note = Line::from(clean(err)).fg(tone(Color::Red));
                }
            }
            if let Some(i) = selected {
                match screen {
                    Apps => {
                        if let Some(side) = preview {
                            self.detail(frame, side, i);
                        } else {
                            note = self.metrics(&self.apps[i]);
                        }
                    }
                    Orgs => note = Line::from(format!("ID   {}", clean(&self.orgs[i].id))).dim(),
                    History => {
                        let run = &self.runs[i];
                        let duration = run
                            .duration_ms
                            .map(|ms| format!("{:.1} s", ms as f64 / 1000.))
                            .unwrap_or_default();
                        note = Line::from(format!(
                            "{}   {}   {}",
                            clean(&run.id),
                            duration,
                            clean(run.last_error.as_deref().unwrap_or(""))
                        ))
                        .dim();
                    }
                    _ => {}
                }
            }
            if screen == Apps && body.width >= 58 {
                let [columns, rest] = Layout::vertical([Length(1), Min(1)]).areas(body);
                frame.render_widget(Line::from(t("columns")).dim().bold(), columns);
                body = rest;
            }
            if visible.is_empty() {
                let empty = if !self.jobs.is_empty() {
                    t("loading")
                } else if self.error.is_some() {
                    t("again")
                } else if !self.page.query.is_empty() {
                    t("no_results")
                } else if screen == Containers {
                    t("shell_empty")
                } else if self.log_screen() {
                    t("no_logs")
                } else {
                    t("empty")
                };
                frame.render_widget(Line::from(empty).dim(), body);
            } else {
                let rows = visible
                    .iter()
                    .enumerate()
                    .map(|(pos, &i)| {
                        selected_text(
                            self.row(i, body.width),
                            self.page.selection.selected() == Some(pos),
                        )
                    })
                    .collect::<Vec<_>>();
                frame.render_stateful_widget(
                    List::new(rows)
                        .highlight_symbol("› ")
                        .highlight_style(highlight()),
                    body,
                    &mut self.page.selection,
                );
            }
        }
        if self.log_screen() {
            for (row, &i) in visible
                .iter()
                .skip(self.page.selection.offset())
                .take(body.height as usize)
                .enumerate()
            {
                let line = self.row(i, body.width).to_string();
                for word in line.split_whitespace() {
                    let url = word.trim_matches(['(', ')', '<', '>', '"', ',']);
                    if let Some(link) = web_url(url) {
                        let start = Line::from(&line[..line.find(url).unwrap()]).width() + 2;
                        let length = Line::from(url).width();
                        if start + length <= body.width as usize {
                            let hit = Rect::new(
                                body.x + start as u16,
                                body.y + row as u16,
                                length as u16,
                                1,
                            );
                            frame
                                .buffer_mut()
                                .set_style(hit, Style::new().fg(accent).underlined());
                            self.links.push((hit, link.to_string()));
                        }
                    }
                }
            }
        }
        if let Some(msg) = self.notice {
            note = Line::from(msg).fg(tone(Color::Green)).bold();
        }
        if let Some(error) = self.error {
            note = Line::from(error).fg(tone(Color::Red)).bold();
        }
        frame.render_widget(Paragraph::new(note).wrap(Wrap { trim: false }), info);
        mark_matches(frame, body, &self.page.query);
        if let Some(query) = &self.palette {
            self.links.clear();
            return self.draw_palette(frame, query);
        }
        (body, visible.len())
    }
}
