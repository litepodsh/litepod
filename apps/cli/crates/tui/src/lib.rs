use litepod_client::settings::{self, t};
mod brand;
mod model;
mod render;
mod shell;
#[cfg(test)]
mod tests;

use std::{
    io::{self, IsTerminal},
    time::{Duration, Instant},
};

use litepod_client::{
    Client,
    auth::{DeviceLogin, origin},
    open_link,
};
use model::{Action, Button, Data, View};
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{
            self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind,
            KeyModifiers, MouseButton, MouseEventKind,
        },
        execute,
    },
    layout::{Margin, Position},
    style::Stylize,
    text::Line,
    widgets::Paragraph,
};

pub async fn run(host: Option<&str>) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut terminal = ratatui::try_init()?;
    let result = browse(&mut terminal, host).await;
    let mouse = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result.and(mouse)
}

async fn session(terminal: &mut DefaultTerminal, client: &Client) -> io::Result<bool> {
    let mut view = View::default();
    view.load(client, false);
    let mut resume = settings::last_org(client.host()).unwrap_or_else(|err| {
        view.error = Some(err);
        None
    });
    let mut phase = 0;
    let mut next = Instant::now();
    loop {
        while let Some(result) = view.jobs.try_join_next() {
            let writing = std::mem::take(&mut view.writing);
            match result.map_err(io::Error::other)? {
                Ok(data) => {
                    let orgs = matches!(data, Data::Organizations(_));
                    view.apply(data);
                    if writing || (orgs && resume.take().is_some_and(|id| view.resume_org(&id))) {
                        view.load(client, false);
                    }
                }
                Err(err) => view.error = Some(err),
            }
            next = Instant::now() + Duration::from_secs(5);
        }
        let can_refresh =
            view.palette.is_none() && !view.searching && view.confirm.is_none() && !view.writing;
        if can_refresh && view.refresh_at.is_some_and(|at| Instant::now() >= at) {
            view.load(client, false);
        } else if view.refresh_at.is_none()
            && view.jobs.is_empty()
            && view.live()
            && Instant::now() >= next
        {
            view.load(client, true);
        }
        let mut list = Default::default();
        terminal.draw(|frame| list = view.draw(frame, client.host(), phase))?;
        phase = (phase + 1) % 10;
        let timeout = if !view.jobs.is_empty() || view.approving() {
            Duration::from_millis(80)
        } else if can_refresh && let Some(at) = view.refresh_at {
            at.saturating_duration_since(Instant::now())
        } else if view.live() {
            next.saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(60)
        };
        if !event::poll(timeout)? {
            continue;
        }
        let (area, count) = list;
        let from_orgs = view.page.screen == model::Screen::Orgs;
        let key = match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    return Ok(false);
                }
                if key.code == KeyCode::Char('k')
                    && key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
                    && !view.searching
                {
                    if view.palette.is_some() {
                        KeyCode::Esc
                    } else {
                        KeyCode::Char('?')
                    }
                } else {
                    key.code
                }
            }
            Event::Mouse(mouse)
                if mouse.kind == MouseEventKind::Up(MouseButton::Left)
                    && view.confirm.is_some() =>
            {
                let inside = view.buttons.iter().any(|(r, b)| {
                    matches!(b, Button::Approve)
                        && r.contains(Position::new(mouse.column, mouse.row))
                });
                if !view.release_approval(inside) {
                    continue;
                }
                KeyCode::Enter
            }
            Event::Mouse(mouse)
                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && let Some(&(_, button)) = view.buttons.iter().find(|(rect, _)| {
                        rect.contains(Position::new(mouse.column, mouse.row))
                    }) =>
            {
                match button {
                    Button::Key(key) => key,
                    Button::Org(pos) => {
                        view.page.selection.select(Some(pos));
                        KeyCode::Enter
                    }
                    Button::Container(pos) => {
                        view.page.selection.select(Some(pos));
                        view.error = None;
                        continue;
                    }
                    Button::Shell(index) => {
                        view.shell = index;
                        view.error = None;
                        continue;
                    }
                    Button::Approve => {
                        view.start_approval();
                        continue;
                    }
                }
            }
            Event::Mouse(mouse)
                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && let Some((_, key)) = view.tabs.iter().find(|(rect, _)| {
                        rect.contains(Position::new(mouse.column, mouse.row))
                    }) =>
            {
                *key
            }
            Event::Mouse(mouse)
                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && let Some((_, url)) = view.links.iter().find(|(rect, _)| {
                        rect.contains(Position::new(mouse.column, mouse.row))
                    }) =>
            {
                if let Err(err) = open_link(url) {
                    view.error = Some(err);
                }
                continue;
            }
            Event::Mouse(mouse)
                if area.contains(Position::new(mouse.column, mouse.row)) && !view.searching =>
            {
                match mouse.kind {
                    MouseEventKind::ScrollDown => KeyCode::Down,
                    MouseEventKind::ScrollUp => KeyCode::Up,
                    MouseEventKind::Down(MouseButton::Left) => {
                        if view.palette.is_none()
                            && (from_orgs || view.page.screen == model::Screen::Containers)
                        {
                            continue;
                        }
                        let row = usize::from(mouse.row - area.y);
                        let offset = if view.palette.is_some() {
                            (view.command + 1).saturating_sub(area.height.into())
                        } else {
                            view.page.selection.offset()
                        };
                        let pos = offset + row;
                        if pos >= count {
                            continue;
                        }
                        if view.palette.is_some() {
                            view.command = pos;
                        } else {
                            view.page.selection.select(Some(pos));
                        }
                        KeyCode::Enter
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        match view.key(key, usize::from(area.height)) {
            Action::Open(url) => {
                if let Err(err) = open_link(&url) {
                    view.error = Some(err);
                }
            }
            Action::Submit(confirm) => {
                let api = client.clone();
                let org = view.orgs[view.org].id.clone();
                view.jobs.spawn(async move {
                    api.operate(&org, &confirm.app, &confirm.op)
                        .await
                        .map(Data::Done)
                });
            }
            Action::EnterShell(i) => {
                view.jobs = Default::default();
                view.error = shell::open(terminal, client, &view, i).await.err();
            }
            Action::Language => view.error = settings::toggle_language().err(),
            Action::Theme => view.error = settings::cycle_theme().err(),
            Action::Quit => return Ok(false),
            Action::Connect => return Ok(true),
            Action::Refresh => view.load(client, false),
            Action::Navigate => {
                view.schedule(client);
                if from_orgs
                    && let Err(err) = settings::remember_org(client.host(), &view.orgs[view.org].id)
                {
                    view.error = Some(err);
                }
            }
            Action::Stay => {}
        }
    }
}

async fn browse(terminal: &mut DefaultTerminal, hostname: Option<&str>) -> io::Result<()> {
    brand::start(terminal)?;
    let mut client = Client::load(hostname);
    let mut instance = hostname.and_then(|host| origin(host).ok());
    let mut error = None;
    let mut pat = false;
    loop {
        if let Ok(current) = &client {
            execute!(io::stdout(), EnableMouseCapture)?;
            if !session(terminal, current).await? {
                return Ok(());
            }
            execute!(io::stdout(), DisableMouseCapture)?;
            client = Err(t("offline"));
            instance = None;
            error = None;
        }
        terminal.draw(|frame| {
            render::base(frame);
            let accent = render::accent();
            let option = |label: &'static str, active| {
                if active {
                    Line::from(label).fg(accent).bold().reversed()
                } else {
                    Line::from(label).bold()
                }
            };
            let lines = vec![
                Line::default(),
                Line::from(instance.as_deref().unwrap_or(t("choose"))),
                Line::default(),
                option(t("oauth"), !pat),
                option("  2  Personal Access Token        ", pat),
                Line::default(),
                Line::from(t("save")).dim(),
                Line::default(),
                Line::from(error.unwrap_or("")).bold(),
                Line::default(),
                Line::from(t("choose_keys")).dim(),
                Line::from(t("preferences")).fg(accent),
            ];
            let area = brand::floating(frame, frame.area(), 76, 16);
            let body = render::panel(frame, area, Line::from(t("welcome")).bold(), true);
            frame.render_widget(
                Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
                body,
            );
        })?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            KeyCode::Char('q') | KeyCode::Esc => break,
            KeyCode::Up | KeyCode::Down => pat = !pat,
            KeyCode::Char('L') => error = settings::toggle_language().err(),
            KeyCode::Char('T') => error = settings::cycle_theme().err(),
            KeyCode::Char('a') => {
                instance = None;
                error = None;
            }
            KeyCode::Char('1' | '2') | KeyCode::Enter => {
                if key.code != KeyCode::Enter {
                    pat = key.code == KeyCode::Char('2');
                }
                if instance.is_none() {
                    let Some(host) = prompt(terminal, t("host_prompt"), false)? else {
                        continue;
                    };
                    match origin(&host) {
                        Ok(url) => instance = Some(url),
                        Err(err) => {
                            error = Some(err);
                            continue;
                        }
                    }
                }
                let Some(url) = instance.as_deref() else {
                    continue;
                };
                client = if pat {
                    let Some(token) = prompt(terminal, &format!("{} {url}", t("token_for")), true)?
                    else {
                        continue;
                    };
                    Client::new(url, token)
                } else {
                    terminal.draw(|frame| {
                        render::base(frame);
                        frame.render_widget(t("requesting"), frame.area().inner(Margin::new(2, 1)));
                    })?;
                    oauth(terminal, url).await?
                };

                if let Ok(connected) = &client {
                    terminal.draw(|frame| {
                        render::base(frame);
                        frame.render_widget(t("saving"), frame.area().inner(Margin::new(2, 1)));
                    })?;
                    if let Err(err) = connected.save().await {
                        client = Err(err);
                    }
                }
                error = client.as_ref().err().copied();
            }
            _ => {}
        }
    }
    Ok(())
}

async fn oauth(
    terminal: &mut DefaultTerminal,
    url: &str,
) -> io::Result<Result<Client, &'static str>> {
    let grant = match DeviceLogin::start(url).await {
        Ok(grant) => grant,
        Err(error) => return Ok(Err(error)),
    };
    let instructions = grant.instructions();
    let link = grant.verification_uri().to_owned();
    grant.open();
    execute!(io::stdout(), EnableMouseCapture)?;
    let result = wait_for_login(terminal, grant, &instructions, &link).await;
    execute!(io::stdout(), DisableMouseCapture)?;
    result
}

async fn wait_for_login(
    terminal: &mut DefaultTerminal,
    grant: DeviceLogin,
    instructions: &str,
    link: &str,
) -> io::Result<Result<Client, &'static str>> {
    let waiting = grant.wait();
    tokio::pin!(waiting);
    loop {
        terminal.draw(|frame| {
            render::base(frame);
            let lines = vec![
                Line::from(t("authorize")).bold(),
                Line::default(),
                Line::from(instructions).underlined(),
                Line::default(),
                Line::from(t("cancel")).dim(),
            ];
            frame.render_widget(
                Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
                frame.area().inner(Margin::new(2, 1)),
            );
        })?;
        tokio::select! {
            result = &mut waiting => return Ok(result),
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {
                if event::poll(Duration::ZERO)? {
                    match event::read()? {
                        Event::Key(key) if key.code == KeyCode::Esc || key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) => return Ok(Err(t("cancelled"))),
                        Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) && mouse.row == 3 && (2..2+link.len()).contains(&usize::from(mouse.column)) => { let _ = open_link(link); }
                        _ => {}
                    }
                }
            }
        }
    }
}

fn prompt(terminal: &mut DefaultTerminal, label: &str, secret: bool) -> io::Result<Option<String>> {
    let mut input = String::new();
    loop {
        terminal.draw(|frame| {
            render::base(frame);
            let value = if secret {
                "•".repeat(input.len().min(32))
            } else {
                input.clone()
            };
            let lines = vec![
                Line::from(t("connect_title")).bold(),
                Line::default(),
                Line::from(label),
                Line::from(format!("› {value}")).reversed(),
                Line::default(),
                Line::from(t("continue_keys")).dim(),
            ];
            frame.render_widget(Paragraph::new(lines), frame.area().inner(Margin::new(2, 1)));
        })?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Esc => return Ok(None),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return Ok(None),
            KeyCode::Enter if !input.is_empty() => return Ok(Some(input)),
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Char(c) if !c.is_control() && input.len() < 2048 => input.push(c),
            _ => {}
        }
    }
}
