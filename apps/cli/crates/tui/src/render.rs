use litepod_client::settings::t;
use std::time::{SystemTime, UNIX_EPOCH};

use litepod_client::{App, Operation, Run, settings::theme, web_url};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Margin, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, List, ListState, Paragraph, Wrap},
};

use crate::model::{SECTIONS, SETTINGS, Screen::*, View};
use ratatui::crossterm::event::KeyCode;
mod dashboard;
mod dialogs;

pub fn clean(s: &str) -> String {
    s.replace(char::is_control, " ")
}

pub(super) fn color(value: Color) -> Color {
    if std::env::var_os("NO_COLOR").is_some() {
        Color::Reset
    } else {
        value
    }
}

fn surface() -> Style {
    let (fg, bg) = match theme() {
        "light" => (Color::Rgb(15, 15, 15), Color::Rgb(250, 250, 250)),
        "dark" => (Color::Rgb(255, 255, 255), Color::Rgb(0, 0, 0)),
        _ => (Color::Reset, Color::Reset),
    };
    Style::new().fg(color(fg)).bg(color(bg))
}

pub fn base(frame: &mut Frame) {
    frame.render_widget(Block::new().style(surface()), frame.area());
}

pub fn dialog_style() -> Style {
    let (fg, bg) = if theme() == "light" {
        (Color::Rgb(15, 15, 15), Color::White)
    } else {
        (Color::Rgb(255, 255, 255), Color::Rgb(17, 17, 17))
    };
    Style::new().fg(color(fg)).bg(color(bg))
}

pub fn accent() -> Color {
    color(if theme() == "light" {
        Color::Rgb(212, 65, 11)
    } else {
        Color::Rgb(255, 106, 31)
    })
}

fn highlight() -> Style {
    if color(Color::Blue) == Color::Reset {
        return Style::new().bold().reversed();
    }
    let bg = match theme() {
        "light" => Color::Rgb(240, 240, 240),
        _ => Color::Rgb(26, 26, 26),
    };
    Style::new().bold().not_dim().bg(bg)
}

fn tone(color_name: Color) -> Color {
    color(match (theme(), color_name) {
        ("light", Color::Green) => Color::Rgb(36, 112, 76),
        ("light", Color::Yellow) => Color::Rgb(138, 100, 16),
        ("light", Color::Red) => Color::Rgb(178, 40, 62),
        (_, Color::Green) => Color::Rgb(95, 191, 143),
        (_, Color::Yellow) => Color::Rgb(217, 164, 65),
        (_, Color::Red) => Color::Rgb(255, 127, 142),
        _ => color_name,
    })
}

fn selected_text(line: Line<'static>, selected: bool) -> Line<'static> {
    if selected && theme() == "auto" && line.style.fg.is_none() {
        line.fg(color(Color::White))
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
        |b| {
            if b >= 1 << 30 {
                format!("{:.1} GiB", b as f64 / 1073741824.)
            } else {
                format!("{:.0} MiB", b as f64 / 1048576.0)
            }
        },
    )
}

fn spark(values: &std::collections::VecDeque<f64>) -> String {
    values
        .iter()
        .map(|n| ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((n / 12.5) as usize).min(7)])
        .collect()
}

impl View {
    fn navigation(&mut self, frame: &mut Frame, area: Rect) {
        let active = self.section();
        let labels = SECTIONS.map(|(_, key)| t(key));
        let width = labels
            .iter()
            .map(|label| label.chars().count())
            .sum::<usize>();
        let available = area.width as usize;
        let compact = width + labels.len() > available;
        let roomy = width + 3 * labels.len() <= available;
        let mut x = area.x;
        for (i, label) in labels.iter().enumerate() {
            let digit = (b'1' + i as u8) as char;
            let selected = SECTIONS[i].0 == active;
            let text = if compact && (!selected || available < 28) {
                digit.to_string()
            } else if roomy {
                format!(" {label} ")
            } else {
                label.to_string()
            };
            let mut tab = Span::raw(text);
            let size = tab.width() as u16;
            if x + size > area.right() {
                break;
            }
            let rect = Rect::new(x, area.y, size, area.height);
            if selected {
                tab = tab.fg(accent()).reversed().bold();
            }
            frame.render_widget(tab, rect);
            if !self.searching && self.palette.is_none() {
                self.tabs.push((rect, KeyCode::Char(digit)));
            }
            x += size + u16::from(available >= 16);
        }
    }

    fn metrics(&self, app: &App) -> Line<'static> {
        let id = &app.application.id;
        let Some(stats) = self.data.stats.get(id) else {
            return Line::from("CPU —    RAM —").dim();
        };
        let mut spans = vec!["CPU  ".dim()];
        if let Some(value) = stats.cpu_percent {
            let graph = self.data.cpu.get(id).map(spark).unwrap_or_default();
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
        let app = &self.data.apps[index];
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

    fn resource_row(&self, i: usize, width: u16, max: f64) -> Line<'static> {
        let app = &self.data.apps[i];
        let value = self.usage(i);
        let label = match value {
            None => "—".into(),
            Some(v) if self.page.metric == 1 => format!("{v:.1}%"),
            Some(v) if v < 1024. => format!("{v:.0} B"),
            Some(v) if v < 1048576. => format!("{:.1} KiB", v / 1024.),
            Some(v) => memory(Some(v as u64)),
        };
        let width = width.saturating_sub(38).min(28) as usize;
        let fill = if max > 0. {
            (value.unwrap_or(0.) / max * width as f64).round() as usize
        } else {
            0
        };
        Line::from(vec![
            format!("{label:>10}  ").bold(),
            "━".repeat(fill).fg(accent()),
            "─".repeat(width.saturating_sub(fill)).dim(),
            format!("  {}  ", clean(&app.application.name)).bold(),
            format!(
                "{} / {}",
                clean(&app.project.name),
                clean(&app.environment.name)
            )
            .dim(),
        ])
    }

    fn row(&self, i: usize, width: u16) -> Line<'static> {
        match self.page.screen {
            Orgs | Containers => unreachable!(),
            Projects => Line::from(clean(&self.data.projects[i].name)).bold(),
            Team => {
                let member = &self.data.members[i];
                Line::from(vec![
                    clean(&member.user.name).bold(),
                    format!(
                        "   {}   ",
                        clean(member.role_name.as_deref().unwrap_or(t("my_account")))
                    )
                    .fg(accent()),
                    clean(&member.user.email).dim(),
                ])
            }
            System => Line::from(t(SETTINGS[i])),
            Activity | Infra => {
                let app = &self.data.apps[i];
                let summary = if self.page.screen == Activity {
                    app.deployed_at.map(age).unwrap_or_default()
                } else {
                    app.containers
                        .as_ref()
                        .map_or("—".into(), |c| format!("{}/{}", c.running, c.total))
                };
                Line::from(vec![
                    format!("{summary:<13}").fg(accent()),
                    format!("{:<22.21}", clean(&app.application.name)).bold(),
                    status(&app.status),
                    format!(
                        "   {} / {}",
                        clean(&app.project.name),
                        clean(&app.environment.name)
                    )
                    .dim(),
                ])
            }
            Dashboard | Apps => {
                let app = &self.data.apps[i];
                if width >= 70 {
                    let id = &app.application.id;
                    let stats = self.data.stats.get(id);
                    let cpu = stats
                        .and_then(|s| s.cpu_percent)
                        .map_or("—".into(), |n| format!("{n:.1}%"));
                    let ram = memory(stats.and_then(|s| s.mem_usage_bytes));
                    let environment = env(app);
                    let mut line = vec![
                        format!("{:<17.16}", clean(&app.application.name)).bold(),
                        format!("{:<12.11}", clean(&app.project.name)).into(),
                        Span::styled(format!("{:<12.11}", environment.content), environment.style),
                        status_label(&app.status, &format!("{:<10.10}", app.status)),
                        format!("{cpu:>7} {ram:>7}").into(),
                    ];
                    if width >= 85 {
                        let graph = self.data.cpu.get(id).map(spark).unwrap_or_default();
                        line.push(format!("  {graph:<12}").fg(accent()));
                    }
                    if width >= 101 {
                        line.push(
                            format!(
                                "  {}",
                                app.deployed_at.map(age).unwrap_or_else(|| "—".into())
                            )
                            .dim(),
                        );
                    }
                    return Line::from(line);
                }
                let mut spans = vec![format!("{:<19.18} ", clean(&app.application.name)).bold()];
                if width >= 58 {
                    spans.push(format!("{:<12.11} ", clean(&app.project.name)).into());
                }
                spans.extend([env(app), "   ".into(), status(&app.status)]);
                Line::from(spans)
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
        let rect = area.centered(Max(66), Max(14));
        if rect.is_empty() {
            return (Rect::default(), 0);
        }
        dialogs::dim(frame);
        let dialog = Block::bordered()
            .border_type(BorderType::Thick)
            .style(dialog_style())
            .border_style(Style::new().bold())
            .title(t("actions").bold());
        let inside = dialog.inner(rect).inner(Margin::new(1, 0));
        frame.render_widget(Clear, rect);
        frame.render_widget(dialog, rect);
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
            let menu = List::new(rows).highlight_symbol("▶ ");
            let mut state = ListState::default().with_selected(Some(self.command));
            frame.render_stateful_widget(menu, list, &mut state);
            mark_matches(frame, list, query);
            if let Some(row) = list.rows().nth(self.command.saturating_sub(state.offset())) {
                frame.buffer_mut().set_style(row, dialogs::primary());
            }
        }
        frame.render_widget(Line::from(t("search_keys")).dim(), footer);
        (list, commands.len())
    }

    pub fn draw(&mut self, frame: &mut Frame, host: &str, phase: usize) -> (Rect, usize) {
        let accent = accent();
        base(frame);
        self.links.clear();
        self.tabs.clear();
        self.buttons.clear();
        let area = frame.area().inner(Margin::new(1, 0));
        let [header, actions, mut body, info, footer] =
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
        self.links.push((
            Rect::new(
                header.x + Line::from(brand).width() as u16 + 2,
                header.y,
                host.len() as u16,
                1,
            ),
            host.to_owned(),
        ));
        self.navigation(frame, actions);
        let (label, hints) = match screen {
            Orgs => (t("organizations"), t("org_keys")),
            Projects => (t("projects"), t("project_apps")),
            Activity => (t("last_deploy").trim(), t("activity_open")),
            Infra => (t("resources"), t("infra_keys")),
            Team => (t("members"), t("team_keys")),
            System => (t("system"), t("system_keys")),
            Dashboard | Apps => (t("applications"), t("app_keys")),
            Detail => (t("summary"), t("detail_keys")),
            Containers => (t("shell_title"), t("shell_keys")),
            History => (t("deployments"), t("run_keys")),
            BuildLog => (t("run"), t("log_keys")),
            Runtime => (t("runtime"), t("log_keys")),
        };
        let visible = self.visible();
        let mut heading = vec![" ".into(), label.fg(accent).bold(), " ".into()];
        if let Some(project) = &self.page.project {
            heading.push(format!(" / {} ", clean(&project.name)).bold());
        }
        if matches!(
            screen,
            Dashboard | Apps | Orgs | Projects | Activity | Infra | Team | History
        ) {
            heading.push(format!(" {} ", visible.len()).dim());
        }
        if matches!(screen, Detail | History | BuildLog | Runtime) {
            let app = &self.data.apps[self.app];
            heading.extend([
                "   /   ".dim(),
                clean(&app.application.name).bold(),
                "   ".into(),
                env(app),
            ]);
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
        let selected = self
            .page
            .selection
            .selected()
            .and_then(|pos| visible.get(pos).copied());
        let mut preview = None;
        if matches!(screen, Dashboard | Apps) && body.width >= 108 && selected.is_some() {
            let [left, right] = Layout::horizontal([Min(74), Length(44)]).areas(body);
            body = left;
            preview = Some(panel(frame, right, Line::from(t("side")).bold(), false));
        }
        if screen == Dashboard {
            body = self.dashboard(frame, body, &visible, selected);
        }
        body = if matches!(screen, Orgs | Containers) {
            self.picker(frame, body, Line::from(heading), visible.len())
        } else {
            panel(frame, body, Line::from(heading), true)
        };
        let hints = if self.searching {
            t("filter_keys")
        } else if area.width < 60 {
            ""
        } else {
            hints
        };
        let mut keys = shortcuts(hints);
        let mut info = info;
        if matches!(screen, Dashboard | Apps | Detail | Containers)
            && !self.searching
            && keys.width() <= info.width as usize
            && self.error.is_none()
            && self.notice.is_none()
        {
            let [note, shortcuts] = Layout::vertical([Length(1), Length(1)]).areas(info);
            info = note;
            frame.render_widget(keys, shortcuts);
            keys = Line::default();
        }
        let tail = shortcuts(t("general_keys"));
        if keys.width() + tail.width() > area.width as usize {
            let first = hints.split("   ").next().unwrap_or_default();
            keys = if matches!(screen, Dashboard | Apps | Detail) && !self.searching {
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
        let mut note = Line::default();
        if screen == Infra {
            let [options, title, rows] =
                Layout::vertical([Length(1), Length(1), Min(1)]).areas(body);
            let names = [t("containers"), "CPU", "RAM", t("disk")];
            let slots = Layout::horizontal([Fill(2), Fill(1), Fill(1), Fill(1)])
                .spacing(1)
                .split(options);
            for (i, &rect) in slots.iter().enumerate() {
                dialogs::chip(frame, rect, names[i], i == self.page.metric);
                if !self.searching {
                    self.buttons.push((
                        rect,
                        crate::model::Button::Key(KeyCode::Char(crate::model::INFRA_KEYS[i])),
                    ));
                }
            }
            let subtitle = if self.page.metric == 0 {
                t("infra_title").to_owned()
            } else {
                format!("↓ {}   ·   {}", names[self.page.metric], t("applications"))
            };
            frame.render_widget(Line::from(subtitle).dim(), title);
            if self.page.metric == 3 {
                note = Line::from(t("disk_scope")).dim();
            }
            body = rows;
        }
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
                    Dashboard | Apps => {
                        if let Some(side) = preview {
                            self.detail(frame, side, i);
                        } else {
                            note = self.metrics(&self.data.apps[i]);
                        }
                    }
                    Orgs => note = Line::from(format!("ID   {}", clean(&self.orgs[i].id))).dim(),
                    Projects => {
                        note =
                            Line::from(format!("ID   {}", clean(&self.data.projects[i].id))).dim()
                    }
                    Team if self.data.members[i].role_name.is_none() => {
                        note = Line::from(t("team_limited")).dim()
                    }
                    Team => note = Line::from(clean(&self.data.members[i].user.email)).dim(),
                    System => {
                        note = Line::from(format!(
                            "litepod v{}   ·   {host}   ·   {}",
                            env!("CARGO_PKG_VERSION"),
                            theme()
                        ))
                        .dim()
                    }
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
            if matches!(screen, Dashboard | Apps) && body.width >= 58 {
                let [columns, rest] = Layout::vertical([Length(1), Min(1)]).areas(body);
                let mut titles = String::from(t(if body.width >= 70 {
                    "dashboard_columns"
                } else {
                    "columns"
                }));
                if body.width >= 85 {
                    titles.push_str("  CPU         ");
                }
                if body.width >= 101 {
                    titles.push_str(t("last_deploy"));
                }
                frame.render_widget(Line::from(titles).dim().bold(), columns);
                body = rest;
            }
            if screen == Containers {
                body = self.shell_buttons(frame, body, &visible);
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
            } else if screen == Orgs {
                self.org_buttons(frame, body, &visible);
            } else if screen != Containers {
                let max = (screen == Infra && self.page.metric > 0)
                    .then(|| self.usage(visible[0]).unwrap_or_default());
                let rows = visible
                    .iter()
                    .enumerate()
                    .map(|(pos, &i)| {
                        selected_text(
                            if let Some(max) = max {
                                self.resource_row(i, body.width, max)
                            } else {
                                self.row(i, body.width)
                            },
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

        if self.confirm.is_some() {
            self.links.clear();
            self.tabs.clear();
            self.buttons.clear();
            self.confirm_dialog(frame);
            return (Rect::default(), 0);
        }
        if let Some(query) = &self.palette {
            self.buttons.clear();
            self.links.clear();
            return self.draw_palette(frame, query);
        }
        (body, visible.len())
    }
}
