use crate::model::{Action, Data, Screen, View};
use litepod_client::{App, Environment, LogLine, Resource, Stats};
use litepod_client::{Domain, Operation, settings::t};
use ratatui::{Terminal, backend::TestBackend, crossterm::event::KeyCode::*};

fn resource(name: &str) -> Resource {
    Resource {
        id: name.into(),
        name: name.into(),
    }
}

fn app(name: &str) -> App {
    App {
        application: resource(name),
        project: resource("Tienda"),
        environment: Environment {
            id: "e".into(),
            name: "prod".into(),
            is_production: true,
        },
        status: "running".into(),
        deployed_at: None,
        domains: vec![],
        containers: None,
    }
}

fn apps() -> View {
    let mut view = View::default();
    view.apply(Data::Organizations(vec![resource("Estudio")]));
    view.key(Enter, 10);
    view.apply(Data::Applications(vec![app("Web"), app("Worker")]));
    view
}

fn render(view: &mut View, width: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, 24)).unwrap();
    term.draw(|frame| {
        view.draw(frame, "https://lp.example", 0);
    })
    .unwrap();
    let buffer = term.backend().buffer();
    buffer
        .content
        .chunks(width.into())
        .map(|line| line.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn filtered_navigation_keeps_the_same_app_after_refresh_and_back() {
    let mut view = apps();
    for c in "/worK".chars() {
        view.key(Char(c), 10);
    }
    view.key(Enter, 10);
    assert_eq!(view.selected(), Some(1));
    view.apply(Data::Applications(vec![app("Worker"), app("Web")]));
    assert_eq!(view.selected(), Some(0));
    view.key(Enter, 10);
    assert!(render(&mut view, 80).contains("Worker"));
    view.key(Esc, 10);
    assert_eq!(view.page.query, "worK");
    for c in format!("?{}", t("history").split_whitespace().last().unwrap()).chars() {
        view.key(Char(c), 10);
    }
    assert!(render(&mut view, 80).contains(t("history")));
    assert!(matches!(view.key(Enter, 10), Action::Refresh));
    assert!(view.page.screen == Screen::History);
    view.key(Esc, 10);
    view.key(Esc, 10);
    assert_eq!(view.visible(), vec![0, 1]);
    for c in "/zzz".chars() {
        view.key(Char(c), 10);
    }
    view.key(Enter, 10);
    assert!(matches!(view.key(Enter, 10), Action::Stay));
    assert!(render(&mut view, 80).contains(t("no_results")));
}

#[test]
fn metrics_are_bounded_and_visible_at_both_widths() {
    let mut view = apps();
    for value in 0..15 {
        view.apply(Data::Metrics(vec![Stats {
            application_id: "Web".into(),
            cpu_percent: Some(value as f64),
            mem_usage_bytes: Some(64 * 1024 * 1024),
            mem_limit_bytes: None,
        }]));
    }
    assert_eq!(view.data.cpu["Web"].len(), 12);
    for width in [80, 120] {
        let text = render(&mut view, width);
        for expected in [
            t("prod"),
            "14.0%",
            "64 MiB",
            "running",
            "Worker",
            t("general_keys").split_whitespace().last().unwrap(),
        ] {
            assert!(text.contains(expected), "{text}");
        }
        assert_eq!(text.contains(t("domains")), width == 120);
    }
}

#[test]
fn log_navigation_pauses_follow_and_strips_controls() {
    let mut view = apps();
    view.key(Char('l'), 10);
    view.apply(Data::Logs(
        ["start", "\x1b[2Jfinish"]
            .map(|text| LogLine {
                text: text.into(),
                level: None,
                ts: None,
            })
            .into(),
    ));
    assert_eq!(view.selected(), Some(1));
    let text = render(&mut view, 80);
    assert!(!text.contains('\x1b'));
    assert!(text.contains("finish"));
    view.key(Up, 10);
    assert_eq!(view.selected(), Some(0));
    assert!(!view.live());
    assert!(matches!(view.key(Char('f'), 10), Action::Refresh));
    assert!(view.live());
    assert_eq!(view.selected(), Some(1));
    view.key(Esc, 10);
    assert!(view.logs.is_empty());
}

#[test]
fn write_requires_exact_name_and_cannot_repeat() {
    let mut view = apps();
    view.key(Char('D'), 10);
    assert!(render(&mut view, 80).contains(t("confirm_deploy")));
    assert!(matches!(view.key(Enter, 10), Action::Stay));
    view.key(Esc, 10);
    assert!(view.confirm.is_none());
    view.key(Down, 10);
    view.key(Char('S'), 10);
    for ch in "Worker".chars() {
        view.key(Char(ch), 10);
    }
    for _ in 0..11 {
        assert!(matches!(view.key(Enter, 10), Action::Stay));
    }
    let Action::Submit(action) = view.key(Enter, 10) else {
        panic!()
    };
    assert_eq!(action.app.application.id, "Worker");
    assert_eq!(action.op, Operation::Stop);
    assert!(matches!(view.key(Enter, 10), Action::Stay));
}

#[test]
fn links_match_screen_positions_and_exclude_unsafe_schemes() {
    let mut view = apps();
    view.data.apps[0].domains = vec![
        Domain {
            url: "https://site.example/path".into(),
            is_primary: true,
        },
        Domain {
            url: "file:///tmp/example".into(),
            is_primary: false,
        },
    ];
    let wide = render(&mut view, 120);
    assert_eq!(view.links.len(), 2);
    for (rect, url) in &view.links {
        let shown = wide
            .lines()
            .nth(rect.y.into())
            .unwrap()
            .chars()
            .skip(rect.x.into())
            .take(rect.width.into())
            .collect::<String>();
        assert_eq!(&shown, url);
    }
    view.key(Char('l'), 10);
    view.apply(Data::Logs(vec![LogLine {
        text: "go https://demo.example/path".into(),
        ts: None,
        level: None,
    }]));
    render(&mut view, 80);
    assert_eq!(view.links[1].1, "https://demo.example/path");
    view.key(Char('?'), 10);
    render(&mut view, 80);
    assert!(view.links.is_empty());
}

#[test]
fn shell_picker_tracks_filtered_target_and_returns_to_app() {
    use litepod_client::shell::{Container, SHELLS};
    let mut view = apps();
    view.key(Down, 10);
    assert!(matches!(view.key(Char('e'), 10), Action::Refresh));
    assert_eq!(view.app, 1);
    view.apply(Data::Targets(
        ["web", "queue"]
            .map(|name| Container {
                container_name: name.into(),
                status: "running".into(),
                service: None,
            })
            .into(),
    ));
    for ch in "/que".chars() {
        view.key(Char(ch), 10);
    }
    view.key(Enter, 10);
    view.key(Right, 10);
    assert_eq!(SHELLS[view.shell], "bash");
    assert!(render(&mut view, 100).contains("bash"));
    assert!(matches!(view.key(Enter, 10), Action::EnterShell(1)));
    view.key(Esc, 10);
    view.key(Esc, 10);
    assert!(view.page.screen == Screen::Dashboard);
    assert_eq!(view.selected(), Some(1));
}

#[test]
fn sections_share_the_selected_org_and_scope_apps_by_project_id() {
    let mut view = View::default();
    assert!(matches!(view.key(Char('2'), 10), Action::Stay));
    view.apply(Data::Organizations(vec![resource("A"), resource("B")]));
    view.key(Down, 10);
    view.key(Char('2'), 10);
    assert_eq!(view.org, 1);
    let mut other = resource("Tienda");
    other.id = "other".into();
    view.apply(Data::Projects(vec![resource("Tienda"), other.clone()]));
    assert!(render(&mut view, 80).contains("Tienda"));
    view.key(Down, 10);
    view.key(Enter, 10);
    let mut worker = app("Worker");
    worker.project = other;
    worker.deployed_at = Some(100);
    let mut web = app("Web");
    web.deployed_at = Some(10);
    view.apply(Data::Applications(vec![web, worker, app("API")]));
    assert_eq!(view.visible(), vec![1]);
    assert!(view.section() == Screen::Projects);
    view.key(Enter, 10);
    assert_eq!(view.app, 1);
    view.key(Esc, 10);
    view.key(Esc, 10);
    assert_eq!(view.selected(), Some(1));
    view.key(Tab, 10);
    assert!(view.page.screen == Screen::Apps);
    assert_eq!(view.visible(), vec![0, 1, 2]);
    view.key(Char('4'), 10);
    assert_eq!(view.visible(), vec![1, 0]);
    view.key(Enter, 10);
    assert!(view.page.screen == Screen::History && view.app == 1);
    view.key(Char('5'), 10);
    view.key(Enter, 10);
    assert!(view.page.screen == Screen::Containers);
    view.key(Char('8'), 10);
    assert!(view.page.screen == Screen::Orgs);
    assert_eq!(view.selected(), Some(1));
    view.key(Up, 10);
    view.key(Char('3'), 10);
    assert_eq!(view.org, 0);
    assert!(view.data.apps.is_empty() && view.data.projects.is_empty());
}

#[test]
fn numbered_tabs_are_clickable_and_respect_text_input() {
    let mut view = apps();
    for (i, (section, label)) in crate::model::SECTIONS.into_iter().enumerate() {
        for width in [32, 80, 120] {
            let text = render(&mut view, width);
            assert_eq!(view.tabs.len(), 8, "{text}");
            if width >= 80 {
                assert!(text.lines().nth(1).unwrap().contains(t(label)), "{text}");
            }
        }
        let key = view.tabs[i].1;
        view.key(key, 10);
        assert!(view.page.screen == section);
    }
    view.key(BackTab, 10);
    assert!(matches!(view.key(Enter, 10), Action::Language));
    for c in "?3".chars() {
        view.key(Char(c), 10);
    }
    assert_eq!(view.palette.as_deref(), Some("3"));
    view.key(Enter, 10);
    assert!(view.page.screen == Screen::Apps);
    view.apply(Data::Applications(vec![app("Web")]));
    for c in "/123".chars() {
        view.key(Char(c), 10);
    }
    assert_eq!(view.page.query, "123");
    view.key(Esc, 10);
    view.key(Char('D'), 10);
    view.key(Char('8'), 10);
    assert_eq!(view.confirm.as_ref().unwrap().input, "8");
}

#[test]
fn selection_keeps_status_color_and_palette_blocks_background() {
    use ratatui::style::Modifier;
    let mut view = apps();
    let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
    let mut list = ratatui::layout::Rect::default();
    term.draw(|frame| {
        list = view.draw(frame, "https://lp.example", 0).0;
    })
    .unwrap();
    let buffer = term.backend().buffer();
    let status = list
        .columns()
        .find(|col| buffer[(col.x, list.y)].symbol() == "●")
        .unwrap();
    let colored = std::env::var_os("NO_COLOR").is_none();
    if colored {
        assert_eq!(
            buffer[(status.x, list.y)].fg,
            buffer[(status.x, list.y + 1)].fg
        );
        assert_ne!(
            buffer[(status.x, list.y)].bg,
            buffer[(status.x, list.y + 1)].bg
        );
    }
    for c in "/w".chars() {
        view.key(Char(c), 10);
    }
    term.draw(|frame| {
        list = view.draw(frame, "https://lp.example", 0).0;
    })
    .unwrap();
    let buffer = term.backend().buffer();
    let matched = &buffer[(list.x + 2, list.y)];
    assert_eq!(matched.symbol(), "W");
    if colored {
        assert_ne!(matched.bg, buffer[(list.x + 3, list.y)].bg);
    } else {
        assert!(matched.modifier.contains(Modifier::UNDERLINED));
    }
    view.key(Enter, 10);
    view.key(Char('?'), 10);
    let mut menu = list;
    term.draw(|frame| {
        menu = view.draw(frame, "https://lp.example", 0).0;
    })
    .unwrap();
    assert!(menu.x > list.x && menu.right() < list.right() && menu.y < list.bottom());
    assert!(view.links.is_empty() && view.tabs.is_empty());
    let buf = term.backend().buffer();
    assert_eq!(buf[(list.x + 2, list.y)].symbol(), "W");
    assert!(buf[(list.x + 2, list.y)].modifier.contains(Modifier::DIM));
    assert!(buf[(1, 0)].modifier.contains(Modifier::DIM));
    let edge = &buf[(menu.x - 2, menu.y)];
    assert_eq!(edge.symbol(), "┃");
    assert!(!edge.modifier.contains(Modifier::DIM));
    let active = &buf[(menu.x, menu.y)];
    assert_eq!(active.symbol(), "▶");
    assert!(!active.modifier.contains(Modifier::DIM));
    if colored {
        use ratatui::style::Color;
        let light = litepod_client::settings::theme() == "light";
        assert_eq!(
            edge.fg,
            if light {
                Color::Rgb(15, 15, 15)
            } else {
                Color::Rgb(255, 255, 255)
            }
        );
        assert_ne!(edge.bg, Color::Reset);
        assert_ne!(edge.bg, edge.fg);
        assert_eq!(active.bg, crate::render::accent());
        assert_ne!(active.bg, buf[(menu.x, menu.y + 1)].bg);
    } else {
        assert!(active.modifier.contains(Modifier::REVERSED));
    }
    view.key(Down, 10);
    term.draw(|frame| {
        view.draw(frame, "https://lp.example", 0);
    })
    .unwrap();
    assert_eq!(term.backend().buffer()[(menu.x, menu.y + 1)].symbol(), "▶");
    view.key(Esc, 10);
    assert!(render(&mut view, 100).contains("Worker"));
    assert_eq!(view.page.query, "w");
}

#[test]
fn startup_fills_the_brand_mark_and_dissolves() {
    use ratatui::style::{Color, Modifier};
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut counts = vec![];
    for p in [0., 0.3, 0.7, 0.9, 1.] {
        term.draw(|f| crate::brand::splash(f, p)).unwrap();
        let pixels = term
            .backend()
            .buffer()
            .content
            .iter()
            .filter(|c| c.symbol() == "█")
            .collect::<Vec<_>>();
        counts.push(pixels.len());
        if p == 0.7 && std::env::var_os("NO_COLOR").is_none() {
            assert!(pixels.iter().any(|c| c.fg == crate::render::accent()));
            assert!(pixels.iter().any(|c| c.fg == Color::Rgb(255, 255, 255)));
            assert!(pixels.iter().all(|c| !c.modifier.contains(Modifier::DIM)));
        }
    }
    assert_eq!(counts[0] + counts[4], 0);
    assert!(0 < counts[1] && counts[1] < counts[2] && counts[2] > counts[3] && counts[3] > 0);
}

#[test]
fn dashboard_follows_the_filter_and_groups_small_apps() {
    let mut view = apps();
    let names = [
        "plane", "hermes", "chatwoot", "grafana", "logto", "runner", "worker",
    ];
    view.apply(Data::Applications(names.iter().map(|s| app(s)).collect()));
    view.apply(Data::Metrics(
        names
            .iter()
            .enumerate()
            .map(|(i, s)| Stats {
                application_id: s.to_string(),
                cpu_percent: Some(20.),
                mem_usage_bytes: Some((7 - i as u64) * 1024 * 1024),
                mem_limit_bytes: None,
            })
            .collect(),
    ));
    view.key(End, 10);
    for width in [60, 80, 110, 120, 180] {
        let text = render(&mut view, width);
        assert!(
            text.contains(t("ram_map")) && text.contains("140.0%"),
            "{text}"
        );
        assert!(text.contains(&format!("◆ {}", t("others"))), "{text}");
    }
    for c in "/worker".chars() {
        view.key(Char(c), 10);
    }
    let text = render(&mut view, 80);
    assert!(
        text.contains("◆ worker") && text.contains("1 MiB") && !text.contains("plane"),
        "{text}"
    );
    view.apply(Data::Metrics(vec![]));
    assert!(!render(&mut view, 80).contains(t("ram_map")));
}

#[test]
fn cached_sections_keep_focus_and_filters_per_organization() {
    let mut v = View::default();
    let client = litepod_client::Client::new("https://test.example", "fixture".into()).unwrap();
    v.apply(Data::Organizations(vec![resource("A"), resource("B")]));
    assert!(!v.resume_org("removed"));
    assert!(v.resume_org("B"));
    v.apply(Data::Applications(vec![app("Web"), app("Worker")]));
    v.key(Down, 10);
    v.key(Char('3'), 10);
    v.schedule(&client);
    assert!(v.jobs.is_empty() && v.refresh_at.unwrap() > std::time::Instant::now());
    assert!(render(&mut v, 80).contains("Worker"));
    for ch in "/web".chars() {
        v.key(Char(ch), 10);
    }
    v.key(Enter, 10);
    v.apply(Data::Applications(vec![app("Worker"), app("Web")]));
    v.key(Char('1'), 10);
    assert_eq!(v.selected(), Some(0));
    v.key(Char('8'), 10);
    v.apply(Data::Organizations(vec![resource("B"), resource("A")]));
    assert_eq!(v.selected(), Some(0));
    v.key(Right, 10);
    v.key(Esc, 10);
    assert!(v.page.screen == Screen::Dashboard && v.org == 0);
    v.key(Char('8'), 10);
    v.key(Right, 10);
    v.key(Char('3'), 10);
    assert!(v.page.query.is_empty() && v.visible().is_empty());
    v.apply(Data::Applications(vec![app("Private")]));
    v.key(Char('8'), 10);
    v.key(Left, 10);
    v.key(Char('3'), 10);
    assert_eq!(v.page.query, "web");
    assert_eq!(v.selected(), Some(1));
    let text = render(&mut v, 80);
    assert!(text.contains("Web") && !text.contains("Private"));
    v.key(Char('8'), 10);
    v.apply(Data::Organizations(vec![resource("A")]));
    assert!(v.active_org.is_none() && v.data.apps.is_empty());
}

#[test]
fn pickers_have_separate_click_targets_and_block_background_input() {
    use crate::model::Button;
    let mut v = View::default();
    v.apply(Data::Organizations(
        (0..15).map(|i| resource(&format!("Org-{i}"))).collect(),
    ));
    v.key(End, 10);
    for width in [36, 80, 132] {
        let text = render(&mut v, width);
        assert!(text.contains("Org-14"), "{text}");
        assert!(
            v.buttons
                .iter()
                .any(|(rect, b)| rect.height >= 3 && matches!(b, Button::Org(14)))
        );
    }
    v.key(Enter, 10);
    v.apply(Data::Applications(vec![app("Web")]));
    v.key(Char('8'), 10);
    assert!(render(&mut v, 100).contains(t("org_current").trim()));
    v.key(Enter, 10);
    v.key(Char('e'), 10);
    v.apply(Data::Targets(vec![litepod_client::shell::Container {
        container_name: "web-1".into(),
        service: Some("frontend".into()),
        status: "running".into(),
    }]));
    let text = render(&mut v, 100);
    assert!(text.contains(t("shell_connect")) && text.contains("web-1"));
    assert_eq!(
        v.buttons
            .iter()
            .filter(|(_, b)| matches!(b, Button::Shell(_)))
            .count(),
        6
    );
    v.key(Char('?'), 10);
    render(&mut v, 100);
    assert!(v.buttons.is_empty());
    v.key(Esc, 10);
    v.key(Esc, 10);
    v.key(Char('S'), 10);
    v.start_approval();
    assert!(!v.approving());
    for ch in "Web".chars() {
        v.key(Char(ch), 10);
    }
    v.start_approval();
    assert!(!v.release_approval(true));
    assert!(matches!(v.key(Enter, 10), Action::Stay));
    v.key(Backspace, 10);
    assert_eq!(v.confirm.as_ref().unwrap().progress(), 0.);
    v.key(Esc, 10);
    assert!(!v.writing && v.confirm.is_none());
}

#[test]
fn infra_ranks_by_resource_and_keeps_unknowns_last() {
    use litepod_client::Containers;
    let mut v = apps();
    v.key(Char('5'), 10);
    assert!(matches!(v.key(Left, 10), Action::Navigate));
    let mut worker = app("Worker");
    worker.containers = Some(Containers {
        total: 2,
        running: 1,
        writable_bytes: Some(5 << 20),
    });
    let mut web = app("Web");
    web.containers = Some(Containers {
        total: 1,
        running: 1,
        writable_bytes: Some(0),
    });
    v.apply(Data::WithDisk(vec![app("Unknown"), web, worker]));
    assert_eq!(v.visible(), vec![2, 1, 0]);
    let text = render(&mut v, 100);
    for label in [t("disk"), "5 MiB", "0 B", "Unknown"] {
        assert!(text.contains(label), "{text}");
    }
    v.key(Left, 10);
    v.apply(Data::Metrics(vec![
        Stats {
            application_id: "Web".into(),
            cpu_percent: Some(5.),
            mem_usage_bytes: Some(8 << 20),
            mem_limit_bytes: None,
        },
        Stats {
            application_id: "Worker".into(),
            cpu_percent: Some(10.),
            mem_usage_bytes: Some(1 << 20),
            mem_limit_bytes: None,
        },
    ]));
    assert_eq!(v.visible(), vec![1, 2, 0]);
    v.key(Left, 10);
    assert_eq!(v.visible(), vec![2, 1, 0]);
    v.key(Char('1'), 10);
    assert!(!render(&mut v, 100).contains(t("disk_scope")));
    v.key(Char('5'), 10);
    assert_eq!(v.page.metric, 1);
    v.key(Char('d'), 10);
    assert_eq!(v.usage(2), Some((5 << 20) as f64));
}
