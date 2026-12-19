use std::io::{self, IsTerminal};

use litepod_client::{
    App, Client, Resource,
    auth::{DeviceLogin, origin},
};
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout, Margin},
    style::{Color, Modifier, Style, Stylize},
    text::Line,
    widgets::{List, ListState, Paragraph},
};

pub async fn run(host: Option<&str>) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut terminal = ratatui::try_init()?;
    let result = browse(&mut terminal, host).await;
    ratatui::restore();
    result
}

#[derive(Default)]
struct View {
    orgs: Vec<Resource>,
    org: Option<usize>,
    apps: Vec<App>,
    selection: ListState,
    error: Option<&'static str>,
}

impl View {
    fn draw(&mut self, frame: &mut Frame, host: &str, loading: bool) {
        let area = frame.area().inner(Margin::new(2, 1));
        let [header, title, body, info, footer] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(2),
            Constraint::Length(1),
        ])
        .areas(area);
        let accent = if std::env::var_os("NO_COLOR").is_some() {
            Color::Reset
        } else {
            Color::Cyan
        };
        let location = if host.is_empty() { "Inicio" } else { host };
        frame.render_widget(
            Line::from(vec![
                "litepod".fg(accent).bold(),
                "   /   ".dim(),
                location.into(),
            ]),
            header,
        );
        if host.is_empty() {
            frame.render_widget(Line::from("Conecta tu instancia").bold(), title);
            let lines = vec![
                Line::from("Elige cómo quieres acceder a tu panel de Litepod."),
                Line::default(),
                Line::from("  1  OAuth · navegador · 90 días  ")
                    .fg(accent)
                    .bold()
                    .reversed(),
                Line::from("  2  Personal Access Token  ").bold(),
                Line::default(),
                Line::from("Sesión temporal. Usa litepod auth login para guardarla.").dim(),
                Line::from(self.error.unwrap_or_default()),
            ];
            frame.render_widget(
                Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
                body,
            );
            frame.render_widget(Line::from("q salir").dim(), footer);
            return;
        }
        let section = match self.org {
            Some(i) => format!("{}   /   Aplicaciones", self.orgs[i].name.escape_debug()),
            None => "Organizaciones".into(),
        };
        frame.render_widget(Line::from(section).bold(), title);
        let keys = if self.org.is_some() {
            "↑↓ elegir    Esc volver    r actualizar    q salir"
        } else {
            "↑↓ elegir    Enter abrir    a conectar    r actualizar    q salir"
        };
        if loading {
            frame.render_widget("Consultando la instancia…", body);
            return;
        }
        frame.render_widget(Line::from(keys).dim(), footer);
        if let Some(error) = self.error {
            frame.render_widget(Paragraph::new(error), body);
            return;
        }
        let rows: Vec<Line> = if self.org.is_some() {
            self.apps
                .iter()
                .map(|app| {
                    let env = if app.environment.is_production {
                        "PRODUCCIÓN".to_string()
                    } else {
                        app.environment.name.escape_debug().to_string()
                    };
                    Line::from(vec![
                        format!("{env}   ").bold(),
                        format!(
                            "{} / {}  ",
                            app.project.name.escape_debug(),
                            app.application.name.escape_debug()
                        )
                        .into(),
                        app.status.escape_debug().to_string().italic(),
                    ])
                })
                .collect()
        } else {
            self.orgs
                .iter()
                .map(|org| Line::from(org.name.escape_debug().to_string()))
                .collect()
        };
        if rows.is_empty() {
            frame.render_widget("Sin resultados para esta cuenta.", body);
            return;
        }
        let list = List::new(rows).highlight_symbol("› ").highlight_style(
            Style::new()
                .fg(accent)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
        );
        frame.render_stateful_widget(list, body, &mut self.selection);
        if let Some(i) = self.selection.selected() {
            let id = match self.org {
                Some(_) => &self.apps[i].application.id,
                None => &self.orgs[i].id,
            };
            frame.render_widget(
                Line::from(format!("ID   {}", id.escape_debug())).dim(),
                info,
            );
        }
    }
}

async fn browse(terminal: &mut DefaultTerminal, hostname: Option<&str>) -> io::Result<()> {
    let mut view = View::default();
    let mut client = Client::load(hostname);
    let mut refresh = true;
    loop {
        let host = client.as_ref().map(Client::host).unwrap_or_default();
        if refresh && let Ok(client) = &client {
            terminal.draw(|f| view.draw(f, host, true))?;
            view.error = match view.org {
                None => client
                    .organizations()
                    .await
                    .map(|items| view.orgs = items)
                    .err(),
                Some(i) => client
                    .apps(&view.orgs[i].id)
                    .await
                    .map(|items| view.apps = items)
                    .err(),
            };
            view.selection.select(Some(0));
            refresh = false;
        }
        terminal.draw(|f| view.draw(f, host, false))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            KeyCode::Char('q') => break,
            KeyCode::Char('r') => refresh = true,
            KeyCode::Down => view.selection.select_next(),
            KeyCode::Up => view.selection.select_previous(),
            KeyCode::Char('a') if view.org.is_none() => {
                client = Err("Sin conexión");
                view = View::default();
            }
            KeyCode::Char('1' | '2') | KeyCode::Enter if client.is_err() => {
                let url = match hostname {
                    Some(host) => host.to_owned(),
                    None => {
                        let Some(url) = prompt(terminal, "Dominio de tu instancia Litepod", false)?
                        else {
                            continue;
                        };
                        url
                    }
                };
                client = match origin(&url) {
                    Err(err) => Err(err),
                    Ok(url) if key.code == KeyCode::Char('2') => {
                        let Some(token) =
                            prompt(terminal, &format!("Token personal para {url}"), true)?
                        else {
                            continue;
                        };
                        Client::new(&url, token)
                    }
                    Ok(url) => oauth(terminal, &url).await?,
                };
                view = View {
                    error: client.as_ref().err().copied(),
                    ..View::default()
                };
                refresh = true;
            }
            KeyCode::Enter
                if view.org.is_none() && view.error.is_none() && !view.orgs.is_empty() =>
            {
                view.org = view.selection.selected();
                refresh = true;
            }
            KeyCode::Esc if view.org.is_some() => {
                view.selection.select(view.org.take());
                view.error = None;
                view.apps.clear();
            }
            KeyCode::Esc => break,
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
    grant.open();
    let waiting = grant.wait();
    tokio::pin!(waiting);
    loop {
        terminal.draw(|frame| {
            let lines = vec![
                Line::from("Autoriza tu terminal en el navegador").bold(),
                Line::default(),
                Line::from(instructions.as_str()).reversed(),
                Line::default(),
                Line::from("Esc cancelar").dim(),
            ];
            frame.render_widget(
                Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
                frame.area().inner(Margin::new(2, 1)),
            );
        })?;
        tokio::select! {
            result = &mut waiting => return Ok(result),
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {
                if event::poll(std::time::Duration::ZERO)? && let Event::Key(key) = event::read()?
                    && (key.code == KeyCode::Esc || key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)) {
                    return Ok(Err("Autorización cancelada"));
                }
            }
        }
    }
}

fn prompt(terminal: &mut DefaultTerminal, label: &str, secret: bool) -> io::Result<Option<String>> {
    let mut input = String::new();
    loop {
        terminal.draw(|frame| {
            let value = if secret {
                "•".repeat(input.len().min(32))
            } else {
                input.clone()
            };
            let lines = vec![
                Line::from("litepod   /   Conectar instancia").bold(),
                Line::default(),
                Line::from(label),
                Line::from(format!("› {value}")).reversed(),
                Line::default(),
                Line::from("Enter continuar    Esc cancelar").dim(),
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
