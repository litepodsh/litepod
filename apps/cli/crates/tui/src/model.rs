use Screen::*;
use litepod_client::settings::t;
use litepod_client::shell::{Container, SHELLS};
use litepod_client::{App, Build, Client, LogLine, Member, Operation, Resource, Run, Stats};
use ratatui::{crossterm::event::KeyCode, layout::Rect, widgets::ListState};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Screen {
    #[default]
    Orgs,
    Dashboard,
    Projects,
    Apps,
    Activity,
    Infra,
    Team,
    System,
    Detail,
    History,
    Containers,
    BuildLog,
    Runtime,
}

pub const SECTIONS: [(Screen, &str); 8] = [
    (Dashboard, "nav_home"),
    (Projects, "nav_projects"),
    (Apps, "nav_apps"),
    (Activity, "nav_activity"),
    (Infra, "nav_infra"),
    (Team, "nav_team"),
    (System, "nav_system"),
    (Orgs, "nav_orgs"),
];

pub const SETTINGS: [&str; 3] = ["switch_language", "switch_theme", "connect"];
pub const INFRA_KEYS: [char; 4] = ['v', 'c', 'm', 'd'];

#[derive(Default)]
pub struct Page {
    pub screen: Screen,
    pub project: Option<Resource>,
    pub selection: ListState,
    pub query: String,
    pub paused: bool,
    pub horizontal: u16,
    pub metric: usize,
    anchor: Option<String>,
}

pub struct Confirmation {
    pub op: Operation,
    pub app: App,
    pub input: String,
    pub warning: &'static str,
    approval: Option<Approval>,
}

enum Approval {
    Keys(u8, Instant),
    Mouse(Instant),
    Released,
}

impl Confirmation {
    pub fn ready(&self) -> bool {
        !self.input.is_empty() && self.input == self.app.application.name
    }

    pub fn progress(&self) -> f64 {
        match self.approval {
            Some(Approval::Keys(n, last)) if last.elapsed() < Duration::from_secs(1) => {
                n as f64 / 12.
            }
            Some(Approval::Mouse(start)) => (start.elapsed().as_secs_f64() / 1.2).min(1.),
            Some(Approval::Released) => 1.,
            _ => 0.,
        }
    }

    fn press(&mut self) -> bool {
        if !self.ready() {
            return false;
        }
        let n = match self.approval {
            Some(Approval::Released) => return true,
            Some(Approval::Keys(n, last)) if last.elapsed() < Duration::from_secs(1) => n + 1,
            _ => 1,
        };
        self.approval = Some(Approval::Keys(n, Instant::now()));
        n >= 12
    }
}

#[derive(Default)]
pub struct OrgData {
    pub projects: Vec<Resource>,
    pub members: Vec<Member>,
    pub apps: Vec<App>,
    pub stats: HashMap<String, Stats>,
    pub disk: HashMap<String, u64>,
    pub cpu: HashMap<String, VecDeque<f64>>,
    pages: HashMap<Screen, Page>,
    loaded: HashMap<Screen, Instant>,
}

#[derive(Default)]
pub struct View {
    pub page: Page,
    back: Vec<Page>,
    pub orgs: Vec<Resource>,
    pub active_org: Option<String>,
    return_section: Option<Screen>,
    pub data: OrgData,
    cache: HashMap<String, OrgData>,
    pub refresh_at: Option<Instant>,
    pub buttons: Vec<(Rect, Button)>,
    pub columns: usize,
    pub containers: Vec<Container>,
    pub shell: usize,
    pub runs: Vec<Run>,
    pub logs: Vec<LogLine>,
    pub build: Option<Build>,
    pub org: usize,
    pub app: usize,
    pub run: usize,
    pub searching: bool,
    pub palette: Option<String>,
    pub command: usize,
    pub links: Vec<(Rect, String)>,
    pub tabs: Vec<(Rect, KeyCode)>,
    pub confirm: Option<Confirmation>,
    pub writing: bool,
    pub notice: Option<&'static str>,
    pub error: Option<&'static str>,
    pub jobs: JoinSet<Result<Data, &'static str>>,
}

#[derive(Clone, Copy)]
pub enum Button {
    Approve,
    Org(usize),
    Container(usize),
    Shell(usize),
    Key(KeyCode),
}

pub enum Data {
    Done(&'static str),
    Organizations(Vec<Resource>),
    Projects(Vec<Resource>),
    Members(Vec<Member>),
    Applications(Vec<App>),
    WithDisk(Vec<App>),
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
    Navigate,
    Connect,
    Quit,
}

impl View {
    pub fn approving(&self) -> bool {
        self.confirm
            .as_ref()
            .is_some_and(|c| c.progress() > 0. && c.progress() < 1.)
    }

    pub fn start_approval(&mut self) {
        if let Some(c) = &mut self.confirm
            && c.ready()
        {
            c.approval = Some(Approval::Mouse(Instant::now()));
        }
    }

    pub fn release_approval(&mut self, inside: bool) -> bool {
        let Some(c) = &mut self.confirm else {
            return false;
        };
        let done = inside && matches!(c.approval, Some(Approval::Mouse(_))) && c.progress() >= 1.;
        c.approval = done.then_some(Approval::Released);
        done
    }

    pub fn resume_org(&mut self, id: &str) -> bool {
        if self.searching || self.palette.is_some() || !self.page.query.is_empty() {
            return false;
        }
        let Some(index) = self.orgs.iter().position(|org| org.id == id) else {
            return false;
        };
        self.page.selection.select(Some(index));
        self.switch(Dashboard);
        true
    }

    pub fn schedule(&mut self, client: &Client) {
        self.jobs = JoinSet::new();
        self.error = None;
        let now = Instant::now();
        let loaded = match self.page.screen {
            Orgs => {
                self.refresh_at = Some(now + Duration::from_millis(350));
                return;
            }
            Infra if self.page.metric == 3 => self.data.loaded.get(&Infra).copied(),
            Infra if self.page.metric > 0 => self.data.loaded.get(&Dashboard).copied(),
            Dashboard | Apps | Activity | Infra => self.data.loaded.get(&Apps).copied(),
            System => return,
            screen => self.data.loaded.get(&screen).copied(),
        };
        if let Some(last) = loaded {
            self.refresh_at =
                Some((last + Duration::from_secs(5)).max(now + Duration::from_millis(350)));
        } else {
            self.load(client, false);
        }
    }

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
            && (matches!(self.page.screen, Dashboard | Apps | Detail | Runtime)
                || self.page.screen == Infra && matches!(self.page.metric, 1 | 2)
                || self.page.screen == BuildLog
                    && self
                        .build
                        .as_ref()
                        .is_some_and(|b| b.run.duration_ms.is_none()))
    }

    pub fn load(&mut self, client: &Client, tick: bool) {
        self.refresh_at = None;
        self.jobs = JoinSet::new();
        self.error = None;
        let api = client.clone();
        if self.page.screen == Orgs {
            self.jobs
                .spawn(async move { api.organizations().await.map(Data::Organizations) });
            return;
        }
        let org = self.orgs[self.org].id.clone();
        match self.page.screen {
            Projects => {
                self.jobs
                    .spawn(async move { api.projects(&org).await.map(Data::Projects) });
                return;
            }
            Team => {
                self.jobs
                    .spawn(async move { api.members(&org).await.map(Data::Members) });
                return;
            }
            System => return,
            _ => {}
        }
        if matches!(
            self.page.screen,
            Dashboard | Apps | Detail | Activity | Infra
        ) {
            let disk = self.page.screen == Infra && self.page.metric == 3;
            if !tick {
                let host = api.clone();
                let id = org.clone();
                self.jobs.spawn(async move {
                    if disk {
                        host.apps_with_disk(&id).await.map(Data::WithDisk)
                    } else {
                        host.apps(&id).await.map(Data::Applications)
                    }
                });
            }
            if matches!(self.page.screen, Dashboard | Apps | Detail)
                || self.page.screen == Infra && matches!(self.page.metric, 1 | 2)
            {
                self.jobs
                    .spawn(async move { api.stats(&org).await.map(Data::Metrics) });
            }
            return;
        }
        let app = self.data.apps[self.app].clone();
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
        let with_disk = matches!(&data, Data::WithDisk(_));
        match data {
            Data::Done(message) => {
                self.notice = Some(message);
                return;
            }
            Data::Organizations(rows) => {
                self.cache
                    .retain(|id, _| rows.iter().any(|org| org.id == *id));
                if let Some(active) = &self.active_org {
                    if let Some(i) = rows.iter().position(|org| org.id == *active) {
                        self.org = i;
                    } else {
                        self.active_org = None;
                        self.data = OrgData::default();
                    }
                }
                self.orgs = rows;
            }
            Data::Projects(rows) => {
                self.data.loaded.insert(Projects, Instant::now());
                self.data.projects = rows;
            }
            Data::Members(rows) => {
                self.data.loaded.insert(Team, Instant::now());
                self.data.members = rows;
            }
            Data::Applications(rows) if self.page.screen == Detail => {
                let current = &mut self.data.apps[self.app];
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
            Data::Applications(rows) | Data::WithDisk(rows) => {
                if with_disk {
                    self.data.loaded.insert(Infra, Instant::now());
                    self.data.disk = rows
                        .iter()
                        .filter_map(|app| {
                            Some((
                                app.application.id.clone(),
                                app.containers.as_ref()?.writable_bytes?,
                            ))
                        })
                        .collect();
                }
                self.data.loaded.insert(Apps, Instant::now());
                self.data.apps = rows;
            }
            Data::Targets(rows) => self.containers = rows,
            Data::Runs(rows) => self.runs = rows,
            Data::Metrics(rows) => {
                self.data.loaded.insert(Dashboard, Instant::now());
                self.data.stats.clear();
                for row in rows {
                    if let Some(value) = row.cpu_percent {
                        let history = self.data.cpu.entry(row.application_id.clone()).or_default();
                        if history.len() == 12 {
                            history.pop_front();
                        }
                        history.push_back(value);
                    }
                    self.data.stats.insert(row.application_id.clone(), row);
                }
                if self.page.screen != Infra || self.page.metric == 0 {
                    return;
                }
            }
            Data::Logs(lines) => self.logs = lines,
            Data::Build(mut build) => {
                self.logs = std::mem::take(&mut build.logs);
                self.build = Some(*build);
            }
        }
        self.restore_selection(id.as_deref());
    }

    fn restore_selection(&mut self, id: Option<&str>) {
        let visible = self.visible();
        let selected = if self.log_screen() && !self.page.paused {
            visible.len().checked_sub(1)
        } else if self.log_screen() {
            self.page
                .selection
                .selected()
                .map(|i| i.min(visible.len().saturating_sub(1)))
        } else {
            id.and_then(|value| visible.iter().position(|&i| self.id(i) == Some(value)))
                .or_else(|| {
                    self.page
                        .selection
                        .selected()
                        .filter(|&pos| pos < visible.len())
                })
        };
        self.page
            .selection
            .select(selected.or_else(|| (!visible.is_empty()).then_some(0)));
    }

    pub fn id(&self, i: usize) -> Option<&str> {
        match self.page.screen {
            Orgs => Some(&self.orgs[i].id),
            Projects => Some(&self.data.projects[i].id),
            Team => Some(&self.data.members[i].user.user_id),
            Dashboard | Apps | Activity | Infra => Some(&self.data.apps[i].application.id),
            History => Some(&self.runs[i].id),
            Containers => Some(&self.containers[i].container_name),
            _ => None,
        }
    }

    pub fn usage(&self, i: usize) -> Option<f64> {
        let id = &self.data.apps[i].application.id;
        match self.page.metric {
            1 => self.data.stats.get(id)?.cpu_percent,
            2 => self.data.stats.get(id)?.mem_usage_bytes.map(|n| n as f64),
            3 => self.data.disk.get(id).map(|&n| n as f64),
            _ => None,
        }
    }

    pub fn visible(&self) -> Vec<usize> {
        let q = self.page.query.to_lowercase();
        let matches = |value: &str| q.is_empty() || value.to_lowercase().contains(&q);
        let len = match self.page.screen {
            Orgs => self.orgs.len(),
            Projects => self.data.projects.len(),
            Team => self.data.members.len(),
            System => SETTINGS.len(),
            Dashboard | Apps | Activity | Infra => self.data.apps.len(),
            History => self.runs.len(),
            Containers => self.containers.len(),
            Detail => 0,
            Runtime | BuildLog => self.logs.len(),
        };
        let mut visible: Vec<_> = (0..len)
            .filter(|&i| match self.page.screen {
                Orgs => matches(&self.orgs[i].name),
                Projects => matches(&self.data.projects[i].name),
                Team => {
                    let member = &self.data.members[i];
                    matches(&member.user.name)
                        || matches(&member.user.email)
                        || member.role_name.as_deref().is_some_and(matches)
                }
                System => matches(t(SETTINGS[i])),
                Dashboard | Apps | Activity | Infra => {
                    let app = &self.data.apps[i];
                    if self
                        .page
                        .project
                        .as_ref()
                        .is_some_and(|p| p.id != app.project.id)
                        || (self.page.screen == Activity && app.deployed_at.is_none())
                    {
                        return false;
                    }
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
            .collect();
        if self.page.screen == Activity {
            visible.sort_by_key(|&i| std::cmp::Reverse(self.data.apps[i].deployed_at));
        } else if self.page.screen == Infra && self.page.metric > 0 {
            visible.sort_by(|&a, &b| {
                self.usage(b)
                    .unwrap_or(-1.)
                    .total_cmp(&self.usage(a).unwrap_or(-1.))
            });
        }
        visible
    }

    pub fn selected(&self) -> Option<usize> {
        self.visible().get(self.page.selection.selected()?).copied()
    }

    pub fn section(&self) -> Screen {
        self.back.get(1).unwrap_or(&self.page).screen
    }

    fn switch(&mut self, screen: Screen) -> Action {
        if self.page.screen == screen && self.page.project.is_none() {
            return Action::Stay;
        }
        if screen == Orgs {
            self.return_section = Some(self.section());
        }
        if self.page.screen == Orgs {
            let Some(org) = self.selected() else {
                return Action::Stay;
            };
            self.org = org;
            let id = &self.orgs[org].id;
            if self.active_org.as_ref() != Some(id) {
                if let Some(previous) = self.active_org.replace(id.clone()) {
                    self.cache.insert(previous, std::mem::take(&mut self.data));
                }
                self.data = self.cache.remove(id).unwrap_or_default();
            }
            self.back.push(std::mem::take(&mut self.page));
        } else {
            let root = if self.back.len() > 1 {
                self.back.remove(1)
            } else {
                self.page.anchor = self.selected().and_then(|i| self.id(i)).map(str::to_owned);
                std::mem::take(&mut self.page)
            };
            self.data.pages.insert(root.screen, root);
        }
        self.back.truncate(1);
        self.refresh_at = None;
        self.logs.clear();
        self.build = None;
        self.runs.clear();
        self.containers.clear();
        self.page = if screen == Orgs {
            self.back.pop().unwrap_or_default()
        } else {
            self.data.pages.remove(&screen).unwrap_or_else(|| Page {
                screen,
                ..Page::default()
            })
        };
        if screen != Orgs {
            let id = self.page.anchor.take();
            self.restore_selection(id.as_deref());
        }
        Action::Navigate
    }

    fn open(&mut self, screen: Screen) -> Action {
        self.refresh_at = None;
        self.page.anchor = self.selected().and_then(|i| self.id(i)).map(str::to_owned);
        self.back.push(std::mem::replace(
            &mut self.page,
            Page {
                screen,
                ..Page::default()
            },
        ));
        self.error = None;
        match screen {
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
            Projects => options.push((Enter, t("project_apps"))),
            Activity => options.push((Enter, t("activity_open"))),
            Infra => options.push((Enter, t("infra_open"))),
            System => options.push((Char('a'), t("connect"))),
            Team => {}
            Dashboard | Apps | Detail => {
                if self.page.screen != Detail {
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
        options.extend(
            SECTIONS
                .iter()
                .enumerate()
                .map(|(i, (_, label))| (Char((b'1' + i as u8) as char), t(label))),
        );
        options.push((Esc, t("back")));
        options.push((Char('q'), t("quit")));
        let query = self.palette.as_deref().unwrap_or("").to_lowercase();
        options.retain(|(_, label)| label.to_lowercase().contains(&query));
        options
    }

    fn begin(&mut self, op: Operation, app: App, warning: &'static str) {
        self.refresh_at = None;
        self.jobs = JoinSet::new();
        self.error = None;
        self.confirm = Some(Confirmation {
            op,
            app,
            warning,
            input: String::new(),
            approval: None,
        });
    }

    pub fn key(&mut self, mut key: KeyCode, height: usize) -> Action {
        use Action::*;
        use KeyCode::*;
        if self.writing {
            return Stay;
        }
        if let Some(confirm) = &mut self.confirm {
            if key != Enter {
                confirm.approval = None;
            }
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
                Enter if confirm.press() => {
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
        if screen == Infra {
            let old = self.page.metric;
            let n = INFRA_KEYS.len();
            let next = match key {
                Right => (old + 1) % n,
                Left => (old + n - 1) % n,
                Char(c) => INFRA_KEYS.iter().position(|&ch| ch == c).unwrap_or(old),
                _ => old,
            };
            if next != old {
                self.page.metric = next;
                self.reset_cursor();
                return if matches!(old, 0 | 3) || matches!(next, 0 | 3) {
                    Navigate
                } else {
                    Stay
                };
            }
        }
        match key {
            Char(digit @ '1'..='8') => {
                return self.switch(SECTIONS[digit as usize - '1' as usize].0);
            }
            Tab | BackTab => {
                let pos = SECTIONS
                    .iter()
                    .position(|(s, _)| *s == self.section())
                    .unwrap();
                let step = if key == Tab { 1 } else { SECTIONS.len() - 1 };
                return self.switch(SECTIONS[(pos + step) % SECTIONS.len()].0);
            }
            Char('q') => return Quit,
            Char('L') => return Language,
            Char('T') => return Theme,
            Char('D' | 'S' | 'I' | 'o') if matches!(screen, Dashboard | Apps | Detail) => {
                let index = if screen != Detail {
                    self.selected()
                } else {
                    Some(self.app)
                };
                let Some(app) = index.map(|i| &self.data.apps[i]) else {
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
                    self.data.apps[self.app].clone(),
                    warning,
                );
            }
            Char('a') if matches!(screen, Orgs | System) => return Connect,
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
            Esc if self.back.len() == 1 => return self.switch(Orgs),
            Esc if screen == Orgs && self.active_org.is_some() => {
                self.page.selection.select(Some(self.org));
                return self.switch(self.return_section.unwrap_or(Dashboard));
            }
            Esc => {
                let Some(previous) = self.back.pop() else {
                    return Quit;
                };
                self.jobs = JoinSet::new();
                self.refresh_at = None;
                self.page = previous;
                self.error = None;
                if !self.log_screen() {
                    self.logs.clear();
                    self.build = None;
                }
            }
            Left | Right if screen == Orgs => {
                let Some(last) = self.visible().len().checked_sub(1) else {
                    return Stay;
                };
                let pos = self.page.selection.selected().unwrap_or(0);
                self.page.selection.select(Some(if key == Left {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(last)
                }));
            }
            Up | Down | PageUp | PageDown | Home | End => {
                let Some(last) = self.visible().len().checked_sub(1) else {
                    return Stay;
                };
                let pos = self.page.selection.selected().unwrap_or(0);
                let step = if screen == Orgs {
                    self.columns.max(1)
                } else {
                    1
                };
                let height = if screen == Orgs {
                    self.buttons.len().max(1)
                } else {
                    height
                };
                let next = match key {
                    Up => pos.saturating_sub(step),
                    PageUp => pos.saturating_sub(height),
                    Down => (pos + step).min(last),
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
                if matches!(screen, Dashboard | Apps | Activity | Infra) {
                    let Some(i) = self.selected() else {
                        return Stay;
                    };
                    self.app = i;
                }
                match (screen, key) {
                    (Orgs, Enter) => return self.switch(Dashboard),
                    (Projects, Enter) => {
                        if let Some(i) = self.selected() {
                            self.open(Apps);
                            self.page.project = Some(self.data.projects[i].clone());
                            self.reset_cursor();
                            return Navigate;
                        }
                    }
                    (System, Enter) => {
                        return match self.selected() {
                            Some(0) => Language,
                            Some(1) => Theme,
                            Some(2) => Connect,
                            _ => Stay,
                        };
                    }
                    (Dashboard | Apps | Detail | Infra, Char('e')) | (Infra, Enter) => {
                        return self.open(Containers);
                    }
                    (Containers, Enter) => {
                        if let Some(i) = self.selected() {
                            return EnterShell(i);
                        }
                    }
                    (Dashboard | Apps, Enter) => return self.open(Detail),
                    (Dashboard | Apps | Detail | Activity, Char('d'))
                    | (Detail | Activity, Enter) => return self.open(History),
                    (Dashboard | Apps | Detail, Char('l')) => return self.open(Runtime),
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
