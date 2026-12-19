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
    assert_eq!(view.cpu["Web"].len(), 12);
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
    view.apps[0].domains = vec![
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
    assert!(view.page.screen == Screen::Apps);
    assert_eq!(view.selected(), Some(1));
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
    assert!(menu.x > list.x && menu.right() < list.right() && menu.y > list.y);
    assert!(view.links.is_empty());
    let buf = term.backend().buffer();
    assert!(buf[(1, 0)].modifier.contains(Modifier::DIM));
    if colored {
        assert_ne!(
            buf[(menu.right() + 2, menu.y)].bg,
            buf[(menu.x, menu.y + 1)].bg
        );
    }
}
