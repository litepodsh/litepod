use Screen::*;
use litepod_client::settings::t;
use litepod_client::shell::{Container, SHELLS};
use litepod_client::{App, Build, Client, LogLine, Operation, Resource, Run, Stats};
use ratatui::{crossterm::event::KeyCode, layout::Rect, widgets::ListState};
use std::collections::{HashMap, VecDeque};
use tokio::task::JoinSet;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Screen {
    #[default]
    Orgs,
    Apps,
    Detail,
    History,
    Containers,
    BuildLog,
    Runtime,
}

#[derive(Default)]
pub struct Page {
    pub screen: Screen,
    pub selection: ListState,
    pub query: String,
    pub paused: bool,
    pub horizontal: u16,
}

pub struct Confirmation {
    pub op: Operation,
    pub app: App,
    pub input: String,
    pub warning: &'static str,
}

#[derive(Default)]
pub struct View {
    pub page: Page,
    back: Vec<Page>,
    pub orgs: Vec<Resource>,
    pub apps: Vec<App>,
    pub containers: Vec<Container>,
    pub shell: usize,
    pub runs: Vec<Run>,
    pub logs: Vec<LogLine>,
    pub build: Option<Build>,
    pub stats: HashMap<String, Stats>,
    pub cpu: HashMap<String, VecDeque<f64>>,
    pub org: usize,
    pub app: usize,
    pub run: usize,
    pub searching: bool,
    pub palette: Option<String>,
    pub command: usize,
    pub links: Vec<(Rect, String)>,
    pub confirm: Option<Confirmation>,
    pub writing: bool,
    pub notice: Option<&'static str>,
    pub error: Option<&'static str>,
    pub jobs: JoinSet<Result<Data, &'static str>>,
}

pub enum Data {
    Done(&'static str),
    Organizations(Vec<Resource>),
    Applications(Vec<App>),
    Metrics(Vec<Stats>),
    Runs(Vec<Run>),
    Targets(Vec<Container>),
    Build(Box<Build>),
    Logs(Vec<LogLine>),
}

pub enum Action {
    Open(String),
    Submit(Box<Confirmation>),
    Language,
    Theme,
    EnterShell(usize),
    Stay,
    Refresh,
    Connect,
    Quit,
}

impl View {
    pub fn log_screen(&self) -> bool {
        matches!(self.page.screen, Runtime | BuildLog)
    }

    pub fn live(&self) -> bool {
        self.confirm.is_none()
            && !self.writing
            && !self.page.paused
            && self.palette.is_none()
            && !self.searching
            && self.error.is_none()
            && (matches!(self.page.screen, Apps | Detail | Runtime)
                || self.page.screen == BuildLog
                    && self
                        .build
                        .as_ref()
                        .is_some_and(|b| b.run.duration_ms.is_none()))
    }

    pub fn load(&mut self, client: &Client, tick: bool) {
        self.jobs = JoinSet::new();
        self.error = None;
        let api = client.clone();
        if self.page.screen == Orgs {
            self.jobs
                .spawn(async move { api.organizations().await.map(Data::Organizations) });
            return;
        }
        let org = self.orgs[self.org].id.clone();
        if matches!(self.page.screen, Apps | Detail) {
            if !tick {
                let host = api.clone();
                let id = org.clone();
                self.jobs
                    .spawn(async move { host.apps(&id).await.map(Data::Applications) });
            }
            self.jobs
                .spawn(async move { api.stats(&org).await.map(Data::Metrics) });
            return;
        }
        let app = self.apps[self.app].clone();
        match self.page.screen {
            Containers => self
                .jobs
                .spawn(async move { api.containers(&org, &app).await.map(Data::Targets) }),
            History => self
                .jobs
                .spawn(async move { api.runs(&org, &app).await.map(Data::Runs) }),
            Runtime => self.jobs.spawn(async move {
                api.logs(&org, &app)
                    .await
                    .map(|logs| Data::Logs(logs.lines))
            }),
            BuildLog => {
                let id = self.runs[self.run].id.clone();
                self.jobs.spawn(async move {
                    api.build(&org, &app, &id)
                        .await
                        .map(|build| Data::Build(Box::new(build)))
                })
            }
            _ => unreachable!(),
        };
    }

    pub fn apply(&mut self, data: Data) {
        let id = self.selected().and_then(|i| self.id(i)).map(str::to_owned);
        match data {
            Data::Done(message) => {
                self.notice = Some(message);
                return;
            }
            Data::Organizations(rows) => self.orgs = rows,
            Data::Applications(rows) if self.page.screen == Detail => {
                let current = &mut self.apps[self.app];
                if let Some(updated) = rows
                    .into_iter()
                    .find(|a| a.application.id == current.application.id)
                {
                    *current = updated;
                } else {
                    self.error = Some(t("gone"));
                }
                return;
            }
            Data::Applications(rows) => self.apps = rows,
            Data::Targets(rows) => self.containers = rows,
            Data::Runs(rows) => self.runs = rows,
            Data::Metrics(rows) => {
                self.stats.clear();
                for row in rows {
                    if let Some(value) = row.cpu_percent {
                        let history = self.cpu.entry(row.application_id.clone()).or_default();
                        if history.len() == 12 {
                            history.pop_front();
                        }
                        history.push_back(value);
                    }
                    self.stats.insert(row.application_id.clone(), row);
                }
                return;
            }
            Data::Logs(lines) => self.logs = lines,
            Data::Build(mut build) => {
                self.logs = std::mem::take(&mut build.logs);
                self.build = Some(*build);
            }
        }
        let visible = self.visible();
        let selected = if self.log_screen() && !self.page.paused {
            visible.len().checked_sub(1)
        } else if self.log_screen() {
            self.page
                .selection
                .selected()
                .map(|i| i.min(visible.len().saturating_sub(1)))
        } else {
            id.and_then(|value| visible.iter().position(|&i| self.id(i) == Some(&value)))
        };
        self.page
            .selection
            .select(selected.or_else(|| (!visible.is_empty()).then_some(0)));
    }

    pub fn id(&self, i: usize) -> Option<&str> {
        match self.page.screen {
            Orgs => Some(&self.orgs[i].id),
            Apps => Some(&self.apps[i].application.id),
            History => Some(&self.runs[i].id),
            Containers => Some(&self.containers[i].container_name),
            _ => None,
        }
    }

    pub fn visible(&self) -> Vec<usize> {
        let q = self.page.query.to_lowercase();
        let matches = |value: &str| q.is_empty() || value.to_lowercase().contains(&q);
        let len = match self.page.screen {
            Orgs => self.orgs.len(),
            Apps => self.apps.len(),
            History => self.runs.len(),
            Containers => self.containers.len(),
            Detail => 0,
            Runtime | BuildLog => self.logs.len(),
        };
        (0..len)
            .filter(|&i| match self.page.screen {
                Orgs => matches(&self.orgs[i].name),
                Apps => {
                    let app = &self.apps[i];
                    matches(&app.application.name)
                        || matches(&app.project.name)
                        || matches(&app.environment.name)
                        || matches(&app.status)
                        || app.domains.iter().any(|d| matches(&d.url))
                }
                Containers => {
                    matches(&self.containers[i].container_name)
                        || self.containers[i].service.as_deref().is_some_and(matches)
                }
                History => {
                    let run = &self.runs[i];
                    matches(&run.status)
                        || matches(&run.id)
                        || run.actor.as_ref().is_some_and(|a| matches(&a.name))
                        || run.commit_message.as_deref().is_some_and(matches)
                        || run.branch.as_deref().is_some_and(matches)
                }
                Runtime | BuildLog => matches(&self.logs[i].text),
                Detail => false,
            })
            .collect()
    }

    pub fn selected(&self) -> Option<usize> {
        self.visible().get(self.page.selection.selected()?).copied()
    }

    fn open(&mut self, screen: Screen) -> Action {
        self.back.push(std::mem::replace(
            &mut self.page,
            Page {
                screen,
                ..Page::default()
            },
        ));
        self.error = None;
        match screen {
            Apps => {
                self.apps.clear();
                self.cpu.clear();
                self.stats.clear();
            }
            Detail => return Action::Stay,
            History => self.runs.clear(),
            Containers => {
                self.containers.clear();
                self.shell = 0;
            }
            Runtime | BuildLog => {
                self.logs.clear();
                self.build = None;
            }
            _ => {}
        }
        Action::Refresh
    }

    fn reset_cursor(&mut self) {
        let count = self.visible().len();
        let pos = if self.log_screen() {
            count.saturating_sub(1)
        } else {
            0
        };
        self.page.selection = ListState::default().with_selected((count > 0).then_some(pos));
    }

    pub fn commands(&self) -> Vec<(KeyCode, &'static str)> {
        use KeyCode::*;
        let mut options = Vec::new();
        match self.page.screen {
            Orgs => {
                options.push((Enter, t("enter_org")));
                options.push((Char('a'), t("connect")));
            }
            Apps | Detail => {
                if self.page.screen == Apps {
                    options.push((Enter, t("overview")));
                }
                options.push((Char('d'), t("history")));
                options.push((Char('l'), t("logs")));
                options.push((Char('e'), t("shell_action")));
                options.push((Char('o'), t("open")));
                options.push((Char('D'), t("deploy")));
                options.push((Char('I'), t("start")));
                options.push((Char('S'), t("stop")));
            }
            Containers => options.push((Enter, t("shell_open"))),
            History => {
                options.push((Enter, t("steps")));
                options.push((Char('B'), t("rollback")));
            }
            Runtime | BuildLog => options.push((Char('f'), t("follow"))),
        }
        if self.page.screen != Detail {
            options.push((Char('/'), t("filter")));
        }
        options.push((Char('r'), t("refresh")));
        options.push((Char('L'), t("switch_language")));
        options.push((Char('T'), t("switch_theme")));
        options.push((Esc, t("back")));
        options.push((Char('q'), t("quit")));
        let query = self.palette.as_deref().unwrap_or("").to_lowercase();
        options.retain(|(_, label)| label.to_lowercase().contains(&query));
        options
    }

    fn begin(&mut self, op: Operation, app: App, warning: &'static str) {
        self.jobs = JoinSet::new();
        self.error = None;
        self.confirm = Some(Confirmation {
            op,
            app,
            warning,
            input: String::new(),
        });
    }

    pub fn key(&mut self, mut key: KeyCode, height: usize) -> Action {
        use Action::*;
        use KeyCode::*;
        if self.writing {
            return Stay;
        }
        if let Some(confirm) = &mut self.confirm {
            match key {
                Esc => self.confirm = None,
                Backspace => {
                    confirm.input.pop();
                }
                Char(c)
                    if !c.is_control()
                        && confirm.input.len() < confirm.app.application.name.len() =>
                {
                    confirm.input.push(c)
                }
                Enter
                    if !confirm.input.is_empty()
                        && confirm.input == confirm.app.application.name =>
                {
                    self.writing = true;
                    return Submit(Box::new(self.confirm.take().unwrap()));
                }
                _ => {}
            }
            return Stay;
        }
        self.notice = None;
        if let Some(query) = &mut self.palette {
            match key {
                Esc => {
                    self.palette = None;
                    return Stay;
                }
                Up => self.command = self.command.saturating_sub(1),
                Down => {
                    self.command = (self.command + 1).min(self.commands().len().saturating_sub(1))
                }
                Backspace => {
                    query.pop();
                    self.command = 0;
                }
                Char(c) if !c.is_control() && query.len() < 64 => {
                    query.push(c);
                    self.command = 0;
                }
                Enter => {
                    let Some(&(action, _)) = self.commands().get(self.command) else {
                        return Stay;
                    };
                    self.palette = None;
                    key = action;
                }
                _ => {}
            }
            if self.palette.is_some() {
                return Stay;
            }
        }
        if self.searching {
            match key {
                Esc => {
                    self.page.query.clear();
                    self.searching = false;
                }
                Enter => self.searching = false,
                Backspace => {
                    self.page.query.pop();
                }
                Char(c) if !c.is_control() && self.page.query.len() < 128 => {
                    self.page.query.push(c)
                }
                _ => return Stay,
            }
            self.reset_cursor();
            return Stay;
        }
        let screen = self.page.screen;
        match key {
            Char('q') => return Quit,
            Char('L') => return Language,
            Char('T') => return Theme,
            Char('D' | 'S' | 'I' | 'o') if matches!(screen, Apps | Detail) => {
                let index = if screen == Apps {
                    self.selected()
                } else {
                    Some(self.app)
                };
                let Some(app) = index.map(|i| &self.apps[i]) else {
                    return Stay;
                };
                if key == Char('o') {
                    if let Some(domain) = app
                        .domains
                        .iter()
                        .find(|d| d.is_primary)
                        .or(app.domains.first())
                    {
                        return Open(domain.url.clone());
                    }
                    self.error = Some(t("no_domain"));
                    return Stay;
                }
                let (op, warning) = match key {
                    Char('D') => (Operation::Deploy, t("confirm_deploy")),
                    Char('I') => (Operation::Start, t("confirm_start")),
                    _ => (Operation::Stop, t("confirm_stop")),
                };
                self.begin(op, app.clone(), warning);
            }
            Char('B') if screen == History => {
                let Some(i) = self.selected() else {
                    return Stay;
                };
                let run = &self.runs[i];
                if run.status != "succeeded"
                    || !matches!(
                        run.source_type.as_deref(),
                        Some("git" | "compose" | "static" | "image")
                    )
                    || run.source_type.as_deref() == Some("git") && run.commit_sha.is_none()
                {
                    self.error = Some(t("invalid_target"));
                    return Stay;
                }
                let warning = if run.source_type.as_deref() == Some("image") {
                    t("confirm_image")
                } else {
                    t("confirm_rollback")
                };
                self.begin(
                    Operation::Rollback(run.id.clone()),
                    self.apps[self.app].clone(),
                    warning,
                );
            }
            Char('a') if screen == Orgs => return Connect,
            Char('r') => return Refresh,
            Char('?') => {
                self.command = 0;
                self.palette = Some(String::new());
            }
            Char('/') if screen != Detail => self.searching = true,
            Esc if !self.page.query.is_empty() => {
                self.page.query.clear();
                self.reset_cursor();
            }
            Esc => {
                let Some(previous) = self.back.pop() else {
                    return Quit;
                };
                self.jobs = JoinSet::new();
                self.page = previous;
                self.error = None;
                if !self.log_screen() {
                    self.logs.clear();
                    self.build = None;
                }
            }
            Up | Down | PageUp | PageDown | Home | End => {
                let Some(last) = self.visible().len().checked_sub(1) else {
                    return Stay;
                };
                let pos = self.page.selection.selected().unwrap_or(0);
                let next = match key {
                    Up => pos.saturating_sub(1),
                    PageUp => pos.saturating_sub(height),
                    Down => (pos + 1).min(last),
                    PageDown => (pos + height).min(last),
                    Home => 0,
                    _ => last,
                };
                self.page.selection.select(Some(next));
                if self.log_screen() {
                    self.page.paused = true;
                }
            }
            Left | Right if self.log_screen() => {
                self.page.horizontal =
                    self.page
                        .horizontal
                        .saturating_add_signed(if key == Left { -16 } else { 16 });
            }
            Char('f') if self.log_screen() => {
                self.page.paused = !self.page.paused;
                if !self.page.paused {
                    self.reset_cursor();
                    return Refresh;
                }
            }
            Left | Right if screen == Containers => {
                self.shell =
                    (self.shell + if key == Left { SHELLS.len() - 1 } else { 1 }) % SHELLS.len();
                self.error = None;
            }
            Enter | Char('d' | 'l' | 'e') => {
                if screen == Apps {
                    let Some(i) = self.selected() else {
                        return Stay;
                    };
                    self.app = i;
                }
                match (screen, key) {
                    (Orgs, Enter) => {
                        if let Some(i) = self.selected() {
                            self.org = i;
                            return self.open(Apps);
                        }
                    }
                    (Apps | Detail, Char('e')) => return self.open(Containers),
                    (Containers, Enter) => {
                        if let Some(i) = self.selected() {
                            return EnterShell(i);
                        }
                    }
                    (Apps, Enter) => return self.open(Detail),
                    (Apps | Detail, Char('d')) | (Detail, Enter) => return self.open(History),
                    (Apps | Detail, Char('l')) => return self.open(Runtime),
                    (History, Enter) => {
                        if let Some(i) = self.selected() {
                            self.run = i;
                            return self.open(BuildLog);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Stay
    }
}
