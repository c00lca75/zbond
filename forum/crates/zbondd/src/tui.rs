//! The ZBOND window as a clickable terminal UI (the trusted window of the desktop app): requests on the left, the
//! selected one's full text and check words on the right with Approve / Decline buttons, the log below, and a command
//! line for everything the line console takes (`seed`, `net …`, `passkey …`, `pair`, `ask …`).
//!
//! Same trust as before: only this terminal can approve. A click or a key arms an action and a second click or Enter
//! confirms it, so a stray key never approves anything. Everything zbondd and its libraries print to stderr is caught
//! (fd 2 → a pipe) and shown in the log pane instead of drawing over the screen.
//! `--plain`, or a stdin / stdout that is not a terminal (scripts, the e2e walks), keeps the line console.

use std::io::{BufRead, BufReader};
use std::os::fd::FromRawFd;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use serde_json::Value;

use zbondd::{cli, Daemon};

const MAX_LOG: usize = 2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Armed {
    None,
    Approve(u64),
    Decline(u64),
}

struct App {
    d: Arc<Daemon>,
    log: Arc<Mutex<Vec<String>>>,
    items: Vec<(u64, String, String)>, // id, state, first line
    sel: ListState,
    input: String,
    armed: Armed,
    log_back: usize, // lines scrolled back from the end
    // hit boxes of the last frame
    list_area: Rect,
    b_yes: Rect,
    b_no: Rect,
    b_confirm: Rect,
    b_cancel: Rect,
}

fn inside(r: Rect, x: u16, y: u16) -> bool {
    r.width > 0 && x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

/// Sends fd 2 into a pipe and its lines into `log`. Returns the saved original stderr (to restore at exit).
fn capture_stderr(log: Arc<Mutex<Vec<String>>>) -> Option<i32> {
    let mut fds = [0i32; 2];
    // SAFETY: plain POSIX calls on fds this process owns; on failure nothing is redirected.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return None;
        }
        let saved = libc::dup(2);
        if saved < 0 || libc::dup2(fds[1], 2) < 0 {
            return None;
        }
        libc::close(fds[1]);
        let r = std::fs::File::from_raw_fd(fds[0]);
        std::thread::spawn(move || {
            for line in BufReader::new(r).lines() {
                let Ok(line) = line else { break };
                let mut l = log.lock().unwrap_or_else(|e| e.into_inner());
                l.push(line);
                if l.len() > MAX_LOG {
                    let n = l.len() - MAX_LOG;
                    l.drain(..n);
                }
            }
        });
        Some(saved)
    }
}

fn restore(saved: Option<i32>) {
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    if let Some(fd) = saved {
        // SAFETY: puts the original stderr back so the exit message and a panic are readable
        unsafe {
            libc::dup2(fd, 2);
        }
    }
}

/// Runs the TUI until Ctrl-C; then the process exits (the daemon stops with its window, as with the line console).
pub fn run(d: Arc<Daemon>, banner: String) -> ! {
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let saved = capture_stderr(Arc::clone(&log));
    {
        let mut l = log.lock().unwrap();
        l.extend(banner.lines().map(str::to_string));
        l.push("Click a request (or ↑↓), then Approve / Decline. Type commands below: seed · net · passkey · pair · help · clear. Ctrl-C quits.".into());
    }
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        restore(saved);
        prev(i);
    }));
    let mut term = ratatui::init();
    let _ = execute!(std::io::stdout(), EnableMouseCapture);
    let mut app = App {
        d,
        log,
        items: vec![],
        sel: ListState::default(),
        input: String::new(),
        armed: Armed::None,
        log_back: 0,
        list_area: Rect::default(),
        b_yes: Rect::default(),
        b_no: Rect::default(),
        b_confirm: Rect::default(),
        b_cancel: Rect::default(),
    };
    loop {
        app.refresh();
        let _ = term.draw(|f| app.draw(f));
        if !event::poll(Duration::from_millis(300)).unwrap_or(false) {
            continue;
        }
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                    restore(saved);
                    eprintln!("zbondd: stopped from its window");
                    std::process::exit(0);
                }
                app.key(k.code);
            }
            Ok(Event::Mouse(m)) => match m.kind {
                MouseEventKind::Down(MouseButton::Left) => app.click(m.column, m.row),
                MouseEventKind::ScrollUp => app.log_back = app.log_back.saturating_add(3),
                MouseEventKind::ScrollDown => app.log_back = app.log_back.saturating_sub(3),
                _ => {}
            },
            _ => {}
        }
    }
}

impl App {
    fn say(&self, s: &str) {
        let mut l = self.log.lock().unwrap_or_else(|e| e.into_inner());
        l.extend(s.lines().map(str::to_string));
    }

    fn refresh(&mut self) {
        let v = self.d.pending_view();
        let mut items: Vec<(u64, String, String)> = v
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| {
                        Some((
                            x.get("id")?.as_u64()?,
                            x.get("state")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            x.get("what")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        items.sort_by_key(|a| std::cmp::Reverse(a.0)); // newest first
        let keep = self.selected_id();
        self.items = items;
        let idx = keep
            .and_then(|id| self.items.iter().position(|x| x.0 == id))
            .or_else(|| self.items.iter().position(|x| x.1 == "waiting"))
            .or(if self.items.is_empty() { None } else { Some(0) });
        self.sel.select(idx);
    }

    fn selected_id(&self) -> Option<u64> {
        self.sel
            .selected()
            .and_then(|i| self.items.get(i))
            .map(|x| x.0)
    }

    fn run_cmd(&mut self, line: &str) {
        let line = line.trim();
        if line == "clear" {
            self.log.lock().unwrap().clear();
            return;
        }
        self.say(&format!("> {line}"));
        if let Some(out) = cli::console(&self.d, line) {
            self.say(&out);
        }
        self.log_back = 0;
    }

    fn act(&mut self, a: Armed) {
        match (self.armed, a) {
            // second step: the same action again, or Enter / the confirm button
            (x, y) if x == y && x != Armed::None => {
                let (id, yes) = match x {
                    Armed::Approve(i) => (i, true),
                    Armed::Decline(i) => (i, false),
                    Armed::None => unreachable!(),
                };
                self.armed = Armed::None;
                self.run_cmd(&format!("{} {id}", if yes { "y" } else { "n" }));
            }
            _ => self.armed = a,
        }
    }

    fn key(&mut self, k: KeyCode) {
        match k {
            KeyCode::Up => self.move_sel(-1),
            KeyCode::Down => self.move_sel(1),
            KeyCode::PageUp => self.log_back = self.log_back.saturating_add(10),
            KeyCode::PageDown => self.log_back = self.log_back.saturating_sub(10),
            KeyCode::Esc => {
                self.armed = Armed::None;
                self.input.clear();
            }
            KeyCode::Enter if self.input.is_empty() => {
                if self.armed != Armed::None {
                    self.act(self.armed);
                }
            }
            KeyCode::Enter => {
                let l = std::mem::take(&mut self.input);
                self.armed = Armed::None;
                self.run_cmd(&l);
            }
            KeyCode::Backspace => {
                self.input.pop();
            }
            // with an empty command line, y / n arm the selected request (Enter confirms)
            KeyCode::Char('y') if self.input.is_empty() => {
                if let Some(id) = self.waiting_selected() {
                    self.armed = Armed::Approve(id);
                }
            }
            KeyCode::Char('n') if self.input.is_empty() => {
                if let Some(id) = self.waiting_selected() {
                    self.armed = Armed::Decline(id);
                }
            }
            KeyCode::Char(c) if self.input.len() < 200 => {
                self.armed = Armed::None;
                self.input.push(c);
            }
            _ => {}
        }
    }

    fn move_sel(&mut self, by: i32) {
        if self.items.is_empty() {
            return;
        }
        let i = self.sel.selected().unwrap_or(0) as i32 + by;
        self.sel
            .select(Some(i.clamp(0, self.items.len() as i32 - 1) as usize));
        self.armed = Armed::None;
    }

    fn waiting_selected(&self) -> Option<u64> {
        let id = self.selected_id()?;
        self.d.pending_text(id).filter(|t| t.2).map(|_| id)
    }

    fn click(&mut self, x: u16, y: u16) {
        if inside(self.b_confirm, x, y) {
            self.act(self.armed);
        } else if inside(self.b_cancel, x, y) {
            self.armed = Armed::None;
        } else if inside(self.b_yes, x, y) {
            if let Some(id) = self.waiting_selected() {
                self.armed = Armed::Approve(id);
            }
        } else if inside(self.b_no, x, y) {
            if let Some(id) = self.waiting_selected() {
                self.armed = Armed::Decline(id);
            }
        } else if inside(self.list_area, x, y) && y > self.list_area.y {
            let row = (y - self.list_area.y - 1) as usize + self.sel.offset();
            if row < self.items.len() {
                self.sel.select(Some(row));
                self.armed = Armed::None;
            }
        }
    }

    fn draw(&mut self, f: &mut ratatui::Frame) {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(8),
                Constraint::Length(10),
                Constraint::Length(3),
            ])
            .split(f.area());
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    " ZBOND ",
                    Style::default().add_modifier(Modifier::BOLD | Modifier::REVERSED),
                ),
                Span::raw(" trusted window — only this terminal approves. Ctrl-C quits."),
            ])),
            rows[0],
        );
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
            .split(rows[1]);
        // requests
        let li: Vec<ListItem> = self
            .items
            .iter()
            .map(|(id, st, what)| {
                let c = match st.as_str() {
                    "waiting" => Color::Yellow,
                    "done" => Color::Green,
                    "failed" => Color::Red,
                    _ => Color::DarkGray,
                };
                ListItem::new(Line::from(vec![
                    Span::raw(format!("#{id} ")),
                    Span::styled(format!("{st:<8} "), Style::default().fg(c)),
                    Span::raw(what.clone()),
                ]))
            })
            .collect();
        self.list_area = cols[0];
        f.render_stateful_widget(
            List::new(li)
                .block(Block::default().borders(Borders::ALL).title(" Requests "))
                .highlight_style(Style::default().add_modifier(Modifier::REVERSED)),
            cols[0],
            &mut self.sel,
        );
        // the selected request
        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(4), Constraint::Length(3)])
            .split(cols[1]);
        let (text, fp, waiting, id) = match self
            .selected_id()
            .and_then(|id| self.d.pending_text(id).map(|t| (t, id)))
        {
            Some(((t, fp, w), id)) => (t, fp, w, Some(id)),
            None => (
                "Nothing to approve. Requests made in the ZBOND page appear here.".into(),
                String::new(),
                false,
                None,
            ),
        };
        let mut body: Vec<Line> = text.lines().map(|l| Line::from(l.to_string())).collect();
        if !fp.is_empty() {
            body.push(Line::from(""));
            body.push(Line::from(vec![
                Span::raw("Check words: "),
                Span::styled(fp, Style::default().add_modifier(Modifier::BOLD)),
            ]));
        }
        f.render_widget(
            Paragraph::new(body).wrap(Wrap { trim: false }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(id.map_or(" Request ".into(), |i| format!(" Request #{i} "))),
            ),
            right[0],
        );
        let btn = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(22),
                Constraint::Length(22),
                Constraint::Min(0),
            ])
            .split(right[1]);
        self.b_yes = Rect::default();
        self.b_no = Rect::default();
        self.b_confirm = Rect::default();
        self.b_cancel = Rect::default();
        let button = |label: String, c: Color| {
            Paragraph::new(Line::from(Span::styled(
                label,
                Style::default().fg(c).add_modifier(Modifier::BOLD),
            )))
            .block(Block::default().borders(Borders::ALL))
        };
        match (self.armed, waiting) {
            (Armed::Approve(a) | Armed::Decline(a), true) if Some(a) == id => {
                let word = if matches!(self.armed, Armed::Approve(_)) {
                    "APPROVE"
                } else {
                    "DECLINE"
                };
                f.render_widget(
                    button(format!(" Really {word} #{a}"), Color::Yellow),
                    btn[0],
                );
                f.render_widget(button(" Cancel (Esc)".into(), Color::Gray), btn[1]);
                f.render_widget(Paragraph::new(" click again or press Enter"), btn[2]);
                self.b_confirm = btn[0];
                self.b_cancel = btn[1];
            }
            (_, true) => {
                f.render_widget(button(" Approve (y)".into(), Color::Green), btn[0]);
                f.render_widget(button(" Decline (n)".into(), Color::Red), btn[1]);
                self.b_yes = btn[0];
                self.b_no = btn[1];
            }
            _ => {}
        }
        // log
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let h = rows[2].height.saturating_sub(2) as usize;
        let end = log
            .len()
            .saturating_sub(self.log_back.min(log.len().saturating_sub(h)));
        let start = end.saturating_sub(h);
        let lines: Vec<Line> = log[start..end]
            .iter()
            .map(|l| Line::from(l.clone()))
            .collect();
        drop(log);
        f.render_widget(
            Paragraph::new(lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Log (wheel / PgUp PgDn) "),
            ),
            rows[2],
        );
        f.render_widget(
            Paragraph::new(format!("> {}", self.input))
                .block(Block::default().borders(Borders::ALL).title(" Command: seed · net [test | main real-zec] · passkey [yes|no|off] · pair · ask all|money · clear ")),
            rows[3],
        );
    }
}
