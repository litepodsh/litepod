use crate::{
    model::View,
    render::{self, clean},
};
use litepod_client::{
    Client,
    settings::t,
    shell::{SHELLS, Shell},
};
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{
            self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent,
            KeyEventKind, KeyModifiers, MouseEventKind,
        },
        execute,
    },
    layout::{Constraint::*, Layout},
    style::Stylize,
    text::Line,
};
use std::{io, time::Duration};
use tui_term::{vt100, widget::PseudoTerminal};

pub async fn open(
    term: &mut DefaultTerminal,
    api: &Client,
    view: &View,
    index: usize,
) -> Result<(), &'static str> {
    let target = &view.containers[index].container_name;
    let app = &view.data.apps[view.app];
    let shell = SHELLS[view.shell];
    let title = format!(
        " >_ {}   ·   {}   /   {}   ·   {} ",
        if app.environment.is_production {
            t("prod").to_owned()
        } else {
            clean(&app.environment.name)
        },
        clean(&app.application.name),
        clean(target),
        shell
    );
    let connect = api.shell(&view.orgs[view.org].id, app, target, shell);
    tokio::pin!(connect);
    let mut session = loop {
        term.draw(|frame| {
            render::base(frame);
            let inside = render::panel(frame, frame.area(), Line::from(title.as_str()), true);
            frame.render_widget(t("shell_connecting"), inside);
        })
        .map_err(|_| t("tty"))?;
        tokio::select! {
            result=&mut connect=>break result?,
            _=tokio::time::sleep(Duration::from_millis(80))=>{
                if event::poll(Duration::ZERO).map_err(|_|t("tty"))?
                    && let Event::Key(key)=event::read().map_err(|_|t("tty"))?
                    && key.code==KeyCode::Esc {return Ok(());}
            }
        }
    };
    execute!(io::stdout(), EnableBracketedPaste).map_err(|_| t("tty"))?;
    let result = interact(term, &mut session, &title).await;
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    session.close().await;
    result
}

// Keep terminal control sequences inside the emulator, including clipboard requests.
#[derive(Default)]
struct Replies(Vec<u8>);
impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        cmd: char,
    ) {
        let arg = params
            .first()
            .and_then(|v| v.first())
            .copied()
            .unwrap_or_default();
        match (first, cmd, arg) {
            (None, 'n', 6) => {
                let (y, x) = screen.cursor_position();
                self.0.extend(format!("\x1b[{};{}R", y + 1, x + 1).bytes());
            }
            (None, 'n', 5) => self.0.extend(b"\x1b[0n"),
            (None, 'c', 0) => self.0.extend(b"\x1b[?1;2c"),
            _ => {}
        }
    }
}

async fn interact(
    term: &mut DefaultTerminal,
    session: &mut Shell,
    title: &str,
) -> Result<(), &'static str> {
    let mut parser = vt100::Parser::new_with_callbacks(24, 80, 2000, Replies::default());
    let mut size = (0, 0);
    let mut dirty = true;
    let mut received = false;
    let mut timer = tokio::time::interval(Duration::from_millis(16));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            data=session.read()=>{
                let Some(bytes)=data? else{return if received {Ok(())}else{Err(t("shell_failed"))}};
                received |= !bytes.is_empty();
                parser.process(&bytes);
                if !parser.callbacks().0.is_empty(){
                    session.send(std::mem::take(&mut parser.callbacks_mut().0)).await?;
                }
                dirty=true;
            }
            _=timer.tick()=>{
                if dirty {
                    let mut next=size;
                    term.draw(|frame|{
                        let [main,footer]=Layout::vertical([Min(1),Length(1)]).areas(frame.area());
                        let inner=render::panel(frame,main,Line::from(title).bold(),true);
                        next=(inner.width.max(1),inner.height.max(1));
                        if next!=size {parser.screen_mut().set_size(next.1,next.0);}
                        if !inner.is_empty(){frame.render_widget(PseudoTerminal::new(parser.screen()),inner);}
                        frame.render_widget(Line::from(t("shell_exit")).dim(),footer);
                    }).map_err(|_|t("tty"))?;
                    if next!=size {session.resize(next.0,next.1).await?;size=next;}
                    dirty=false;
                }
                for _ in 0..64 {
                    if !event::poll(Duration::ZERO).map_err(|_|t("tty"))? {break;}
                    let input=match event::read().map_err(|_|t("tty"))? {
                        Event::Resize(..)=>{dirty=true;continue;}
                        Event::Key(k) if k.kind!=KeyEventKind::Release=>{
                            if k.code==KeyCode::Char(']') && k.modifiers.contains(KeyModifiers::CONTROL){return Ok(());}
                            encode(k,parser.screen().application_cursor())
                        }
                        Event::Paste(s) if parser.screen().bracketed_paste()=>format!("\x1b[200~{s}\x1b[201~").into_bytes(),
                        Event::Paste(s)=>s.into_bytes(),
                        Event::Mouse(m)=>{
                            let offset=parser.screen().scrollback();
                            let next=match m.kind {
                                MouseEventKind::ScrollUp=>offset+3,
                                MouseEventKind::ScrollDown=>offset.saturating_sub(3),
                                _=>continue,
                            };
                            parser.screen_mut().set_scrollback(next);
                            dirty=true;
                            continue;
                        }
                        _=>continue,
                    };
                    if !input.is_empty(){
                        parser.screen_mut().set_scrollback(0);
                        session.send(input).await?;
                    }
                }
            }
        }
    }
}

fn encode(key: KeyEvent, application_cursor: bool) -> Vec<u8> {
    use KeyCode::*;
    let mut out = match key.code {
        Char(c) if key.modifiers.contains(KeyModifiers::CONTROL) && c.is_ascii() => {
            vec![c as u8 & 31]
        }
        Char(c) => c.to_string().into_bytes(),
        Enter => vec![b'\r'],
        Esc => vec![27],
        Backspace => vec![127],
        Tab => vec![9],
        BackTab => b"\x1b[Z".to_vec(),
        Delete => b"\x1b[3~".to_vec(),
        Insert => b"\x1b[2~".to_vec(),
        PageUp => b"\x1b[5~".to_vec(),
        PageDown => b"\x1b[6~".to_vec(),
        Up | Down | Right | Left | Home | End => vec![
            27,
            if application_cursor { b'O' } else { b'[' },
            match key.code {
                Up => b'A',
                Down => b'B',
                Right => b'C',
                Left => b'D',
                Home => b'H',
                _ => b'F',
            },
        ],
        F(n @ 1..=4) => vec![27, b'O', b'P' + n - 1],
        F(n @ 5..=12) => format!(
            "\x1b[{}~",
            [15, 17, 18, 19, 20, 21, 23, 24][(n - 5) as usize]
        )
        .into_bytes(),
        _ => return vec![],
    };
    if key.modifiers.contains(KeyModifiers::ALT) {
        out.insert(0, 27);
    }
    out
}

#[test]
fn shell_input_and_cursor_report() {
    assert_eq!(
        encode(
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            false
        ),
        [3]
    );
    assert_eq!(encode(KeyCode::Up.into(), true), b"\x1bOA");
    assert_eq!(encode(KeyCode::Char('ñ').into(), false), "ñ".as_bytes());
    let mut p = vt100::Parser::new_with_callbacks(24, 80, 0, Replies::default());
    p.process(b"\x1b[32mhello\x1b[0m\x1b[6n");
    assert_eq!(p.callbacks().0, b"\x1b[1;6R");
    assert_eq!(p.screen().contents(), "hello");
}
