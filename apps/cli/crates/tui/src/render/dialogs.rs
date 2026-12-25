use super::*;
use crate::model::Button;
use litepod_client::shell::SHELLS;

pub(super) fn dim(frame: &mut Frame) {
    let area = frame.area();
    let muted = if theme() == "light" { 145 } else { 165 };
    frame.buffer_mut().set_style(
        area,
        surface()
            .fg(color(Color::Rgb(muted, muted, muted)))
            .dim()
            .not_bold()
            .not_reversed()
            .not_underlined(),
    );
}

fn dialog(frame: &mut Frame, rect: Rect, title: Line) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .style(dialog_style())
        .title(title.bold());
    let inside = block.inner(rect).inner(Margin::new(1, 0));
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);
    inside
}

pub(super) fn primary() -> Style {
    if accent() == Color::Reset {
        return Style::new().bold().reversed();
    }
    let ink = if theme() == "light" {
        Color::White
    } else {
        Color::Rgb(10, 10, 10)
    };
    Style::new().bg(accent()).fg(ink).bold()
}

pub(super) fn chip(frame: &mut Frame, rect: Rect, text: &str, selected: bool) {
    let style = if selected {
        primary()
    } else {
        highlight().not_reversed()
    };
    frame.render_widget(Paragraph::new(text).centered().style(style), rect);
}

impl View {
    pub(super) fn picker(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        title: Line,
        count: usize,
    ) -> Rect {
        crate::brand::dots(frame, area);
        let muted = if theme() == "light" { 211 } else { 75 };
        frame.buffer_mut().set_style(
            area,
            Style::new().fg(color(Color::Rgb(muted, muted, muted))),
        );
        let search = if self.searching || !self.page.query.is_empty() {
            2
        } else {
            0
        };
        let (width, height) = if self.page.screen == Orgs {
            self.columns = (area.width.saturating_sub(4) as usize / 30)
                .clamp(1, 3)
                .min(count.max(1));
            let rows = count.clamp(1, 12).div_ceil(self.columns);
            ((self.columns as u16 * 32 + 4).max(48), 4 + 4 * rows as u16)
        } else {
            (78, 11 + count.clamp(1, 7) as u16)
        };
        let rect = area.centered(Max(width), Max(height + search));
        dialog(frame, rect, title)
    }

    pub(super) fn org_buttons(&mut self, frame: &mut Frame, area: Rect, items: &[usize]) {
        if area.is_empty() {
            return;
        }
        let cols = self.columns;
        let selected = self.page.selection.selected().unwrap_or(0);
        let h = area.height.min(4);
        let rows = (area.height / h) as usize;
        let start = (selected / cols).saturating_sub(rows - 1) * cols;
        let w = area.width / cols as u16;
        let top = area.y + (area.height - rows as u16 * h) / 2;
        for (j, &idx) in items.iter().skip(start).take(rows * cols).enumerate() {
            let pos = start + j;
            let org = &self.orgs[idx];
            let current = self.active_org.as_ref() == Some(&org.id);
            let focus = pos == selected;
            let rect = Rect::new(
                area.x + (j % cols) as u16 * w,
                top + (j / cols) as u16 * h,
                w,
                h,
            )
            .inner(Margin::new(u16::from(w >= 24), 0));
            let name = clean(&org.name);
            let mark = if current {
                t("org_current")
            } else if focus {
                t("org_open")
            } else {
                ""
            };
            let inner = if h >= 3 {
                let border = Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(if focus {
                        Style::new().fg(accent()).bold()
                    } else {
                        Style::new().dim()
                    })
                    .title_bottom(Line::from(mark).right_aligned().fg(accent()));
                let inner = border.inner(rect);
                frame.render_widget(border, rect);
                inner
            } else {
                rect
            };
            let icon = if current {
                "●"
            } else if focus {
                "›"
            } else {
                "◇"
            };
            let text = format!(" {icon}  {name}");
            let style = if focus {
                primary()
            } else {
                Style::new().bold()
            };
            frame.render_widget(
                Paragraph::new(text).style(style),
                inner.rows().next().unwrap_or_default(),
            );
            if let Some(row) = inner.rows().nth(1) {
                let id = clean(&org.id);
                let short = id.chars().take(12).collect::<String>();
                frame.render_widget(Line::from(format!("    ID  {short}")).dim(), row);
            }
            if !self.searching {
                self.buttons.push((rect, Button::Org(pos)));
            }
        }
    }

    pub(super) fn shell_buttons(&mut self, frame: &mut Frame, area: Rect, items: &[usize]) -> Rect {
        let gap = u16::from(area.height >= 8);
        let [context, _, targets, _, label, chips, _, action] = Layout::vertical([
            Length(gap),
            Length(gap),
            Min(1),
            Length(gap),
            Length(1),
            Length(if area.height >= 10 && area.width >= 48 {
                3
            } else {
                1
            }),
            Length(gap),
            Length(1),
        ])
        .areas(area);
        let app = &self.data.apps[self.app];
        frame.render_widget(
            Line::from(vec![
                ">_ ".fg(accent()),
                clean(&app.project.name).dim(),
                " / ".dim(),
                clean(&app.application.name).bold(),
                "   ".into(),
                env(app),
                format!("   ·   {}  {}", t("containers"), items.len()).dim(),
            ]),
            context,
        );
        let selected = self.page.selection.selected().unwrap_or(0);
        let capacity = targets.height.max(1) as usize;
        let start = (selected + 1).saturating_sub(capacity);
        for (j, &i) in items.iter().skip(start).take(capacity).enumerate() {
            let Some(row) = targets.rows().nth(j) else {
                break;
            };
            let c = &self.containers[i];
            let focus = j + start == selected;
            let mut line = Line::from(vec![
                if focus {
                    " ◉  ".fg(accent())
                } else {
                    " ○  ".dim()
                },
                clean(&c.container_name).bold(),
                format!("   {}", clean(c.service.as_deref().unwrap_or(""))).dim(),
            ]);
            if focus {
                line = line.style(highlight());
            }
            frame.render_widget(Paragraph::new(line), row);
            if !self.searching {
                self.buttons.push((row, Button::Container(j + start)));
            }
        }
        frame.render_widget(Line::from(t("shell_interpreter")).dim(), label);
        let slots = Layout::horizontal([Fill(1); SHELLS.len()])
            .spacing(1)
            .split(chips);
        for (i, (&rect, name)) in slots.iter().zip(SHELLS).enumerate() {
            let inside = if rect.height == 3 {
                let block = Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(if i == self.shell {
                        Style::new().fg(accent())
                    } else {
                        Style::new().dim()
                    });
                let inside = block.inner(rect);
                frame.render_widget(block, rect);
                inside
            } else {
                rect
            };
            chip(frame, inside, name, i == self.shell);
            if !self.searching {
                self.buttons.push((rect, Button::Shell(i)));
            }
        }
        let [cancel, connect] = Layout::horizontal([Fill(1), Fill(2)])
            .spacing(2)
            .areas(action);
        chip(frame, cancel, t("cancel"), false);
        let enabled = self.selected().is_some() && !self.searching;
        chip(
            frame,
            connect,
            &format!("{}   ›  {}", t("shell_connect"), SHELLS[self.shell]),
            enabled,
        );
        self.buttons.push((cancel, Button::Key(KeyCode::Esc)));
        if enabled {
            self.buttons.push((connect, Button::Key(KeyCode::Enter)));
        }
        targets
    }

    pub(super) fn confirm_dialog(&mut self, frame: &mut Frame) {
        dim(frame);
        let c = self.confirm.as_ref().unwrap();
        let app = &c.app;
        let rect = frame.area().centered(
            Max(78),
            Max(
                if matches!(c.op, Operation::Rollback(_)) || frame.area().width < 70 {
                    15
                } else {
                    12
                },
            ),
        );
        let body = dialog(frame, rect, Line::from(t("confirm")).fg(accent()));
        let [details, field, _, buttons] =
            Layout::vertical([Min(1), Length(2), Length(1), Length(1)]).areas(body);
        let mut lines = vec![
            Line::from(c.warning).fg(tone(Color::Yellow)).bold(),
            Line::default(),
            Line::from(vec![
                clean(&app.application.name).bold(),
                "   ".into(),
                env(app),
            ]),
            Line::from(format!(
                "{} / {} / {}",
                clean(&self.orgs[self.org].name),
                clean(&app.project.name),
                clean(&app.environment.name)
            )),
            Line::from(format!("ID   {}", clean(&app.application.id))).dim(),
        ];
        if let Operation::Rollback(id) = &c.op {
            lines.push(Line::from(format!("↶ {}", clean(id))));
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), details);
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(vec![
                    t("type_name").into(),
                    "  ".into(),
                    clean(&app.application.name).fg(accent()).bold(),
                ]),
                Line::from(format!("› {}▏", c.input)).style(highlight()),
            ]),
            field,
        );
        let [cancel, approve] = Layout::horizontal([Length(16), Min(1)])
            .spacing(2)
            .areas(buttons);
        chip(frame, cancel, t("cancel"), false);
        self.buttons.push((cancel, Button::Key(KeyCode::Esc)));
        let progress = c.progress();
        let label = if progress >= 1. {
            t("release_approve")
        } else {
            t("hold_approve")
        };
        chip(frame, approve, label, false);
        if c.ready() {
            frame
                .buffer_mut()
                .set_style(approve, Style::new().fg(accent()).bold());
            let filled = Rect {
                width: (approve.width as f64 * progress).round() as u16,
                ..approve
            };
            frame.buffer_mut().set_style(filled, primary());
            self.buttons.push((approve, Button::Approve));
        } else {
            frame.buffer_mut().set_style(approve, Style::new().dim());
        }
    }
}
