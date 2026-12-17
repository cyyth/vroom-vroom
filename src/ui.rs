//! Terminal setup, event loop and rendering.
//!
//! The UI is drawn on `/dev/tty` (falling back to stderr) so that stdout
//! carries nothing but the selected path.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ratatui::Frame;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::{cursor, execute, terminal};
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};

use crate::app::{Action, App, Mode};
use crate::cache::Cache;
use crate::preview::PreviewWorker;
use crate::walker::{self, Scan, WalkEvent};

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const MIN_PREVIEW_WIDTH: u16 = 80;

const ACCENT: Color = Color::Cyan;
const MATCH: Color = Color::Yellow;
const MUTED: Color = Color::DarkGray;
const BORDER: Color = Color::DarkGray;
const SELECT_BG: Color = Color::Rgb(45, 50, 65);

/// Everything the event loop needs besides the app state.
pub struct Session {
    pub all: bool,
    /// `None` when caching is disabled (`--no-cache`).
    pub cache: Option<Cache>,
}

enum Output {
    Tty(File),
    Stderr(io::Stderr),
}

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Output::Tty(f) => f.write(buf),
            Output::Stderr(e) => e.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Output::Tty(f) => f.flush(),
            Output::Stderr(e) => e.flush(),
        }
    }
}

fn open_output() -> Output {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map(Output::Tty)
        .unwrap_or_else(|_| Output::Stderr(io::stderr()))
}

fn restore_terminal() {
    let _ = terminal::disable_raw_mode();
    let mut out = open_output();
    let _ = execute!(out, terminal::LeaveAlternateScreen, cursor::Show);
}

/// Run the interactive picker. Returns the chosen absolute path, or `None`
/// if the user cancelled.
pub fn run(mut app: App, session: Session) -> Result<Option<PathBuf>> {
    terminal::enable_raw_mode().context("cannot enable raw mode (is a terminal attached?)")?;
    let mut out = open_output();
    if let Err(e) = execute!(out, terminal::EnterAlternateScreen) {
        restore_terminal();
        return Err(e).context("cannot enter alternate screen");
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        hook(info);
    }));

    let result = Terminal::new(CrosstermBackend::new(out))
        .context("cannot initialise terminal")
        .and_then(|mut term| event_loop(&mut term, &mut app, &session));
    restore_terminal();
    result
}

fn event_loop<W: Write>(
    term: &mut Terminal<CrosstermBackend<W>>,
    app: &mut App,
    session: &Session,
) -> Result<Option<PathBuf>> {
    let previews = PreviewWorker::spawn();
    let mut requested: Option<PathBuf> = None;
    let mut scan = Some(start_scan(app, session.all));
    let started = Instant::now();

    loop {
        // Drain scan results.
        let mut finished = false;
        if let Some(s) = &scan {
            for ev in s.rx.try_iter() {
                match ev {
                    WalkEvent::Batch(b) => app.on_batch(b),
                    WalkEvent::Done => finished = true,
                }
            }
        }
        if finished {
            scan = None;
            app.on_scan_done();
            if let Some(cache) = &session.cache {
                if let Err(e) = cache.store(&app.root, session.all, &app.items) {
                    app.notice = Some(format!("cache: {e:#}"));
                }
            }
        }
        app.refilter();

        // Keep the preview in sync with the selection.
        if app.show_preview {
            for p in previews.rx.try_iter() {
                if requested.as_deref() == Some(p.path.as_path()) {
                    app.preview = Some(p);
                }
            }
            let want = app.selected_path();
            if want != requested {
                if let Some(path) = &want {
                    previews.request(path.clone());
                } else {
                    app.preview = None;
                }
                requested = want;
            }
        }

        let tick = (started.elapsed().as_millis() / 80) as usize;
        term.draw(|f| render(f, app, tick))?;

        let timeout = if app.scanning {
            Duration::from_millis(80)
        } else {
            Duration::from_millis(250)
        };
        if !event::poll(timeout)? {
            continue;
        }
        // Handle every queued event before redrawing, so key repeat and
        // fast typing never fall behind.
        loop {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => match app.handle_key(key) {
                    Action::Continue => {}
                    Action::Cancel => return Ok(None),
                    Action::Select(p) => return Ok(Some(p)),
                    Action::Refresh => {
                        drop(scan.take());
                        scan = Some(start_scan(app, session.all));
                        app.notice = Some("refreshing…".into());
                    }
                },
                Event::Resize(..) => term.autoresize()?,
                _ => {}
            }
            if !event::poll(Duration::ZERO)? {
                break;
            }
        }
    }
}

fn start_scan(app: &mut App, all: bool) -> Scan {
    app.begin_scan();
    walker::spawn(app.root.clone(), all)
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn rounded(title: Line<'static>) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER))
        .padding(Padding::horizontal(1))
        .title(title)
}

fn render(f: &mut Frame, app: &mut App, tick: usize) {
    let area = f.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .split(area);

    render_search(f, app, rows[0], tick);

    let show_preview = app.show_preview && area.width >= MIN_PREVIEW_WIDTH;
    let body = if show_preview {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(rows[1])
    } else {
        Layout::default()
            .constraints([Constraint::Percentage(100)])
            .split(rows[1])
    };
    render_list(f, app, body[0]);
    if show_preview {
        render_preview(f, app, body[1]);
    }
    render_status(f, app, rows[2]);
}

fn render_search(f: &mut Frame, app: &App, area: Rect, tick: usize) {
    let root = display_root(&app.root);
    let title = Line::from(vec![
        Span::raw(" "),
        Span::styled("vroom-vroom", Style::default().fg(ACCENT).bold()),
        Span::styled(format!(" {root} "), Style::default().fg(MUTED)),
    ]);
    let mut right = vec![Span::raw(" ")];
    if app.scanning {
        right.push(Span::styled(
            format!("{} indexing ", SPINNER[tick % SPINNER.len()]),
            Style::default().fg(ACCENT),
        ));
    }
    right.push(Span::styled(
        format!("{}/{} ", app.matches.len(), app.items.len()),
        Style::default().fg(MUTED),
    ));
    let block = rounded(title).title_top(Line::from(right).right_aligned());

    let prompt_style = match app.mode {
        Mode::Insert => Style::default().fg(ACCENT).bold(),
        Mode::Normal => Style::default().fg(Color::Magenta).bold(),
    };
    let mut spans = vec![Span::styled("❯ ", prompt_style)];
    if app.input.is_empty() {
        spans.push(Span::styled("type to search…", Style::default().fg(MUTED)));
    } else {
        spans.push(Span::raw(app.query()));
    }
    let inner = block.inner(area);
    f.render_widget(Paragraph::new(Line::from(spans)).block(block), area);

    // Place the terminal cursor; in normal mode it sits on a character.
    let cursor_x = inner.x + 2 + app.input.cursor() as u16;
    if cursor_x < inner.right() {
        f.set_cursor_position(Position::new(cursor_x, inner.y));
    }
}

fn render_list(f: &mut Frame, app: &mut App, area: Rect) {
    let block = rounded(Line::from(Span::styled(
        " directories ",
        Style::default().fg(MUTED),
    )));
    let inner = block.inner(area);
    f.render_widget(block, area);

    app.list_height = inner.height as usize;
    app.scroll_into_view();

    if app.matches.is_empty() {
        let msg = if app.scanning {
            "searching…"
        } else {
            "no matches"
        };
        f.render_widget(
            Paragraph::new(Span::styled(format!("  {msg}"), Style::default().fg(MUTED))),
            inner,
        );
        return;
    }

    let query = app.query();
    let width = inner.width.saturating_sub(2) as usize;
    let end = (app.offset + inner.height as usize).min(app.matches.len());
    let mut lines = Vec::with_capacity(end - app.offset);
    for row in app.offset..end {
        let idx = app.matches[row].idx as usize;
        let item = &app.items[idx];
        let indices = if query.trim().is_empty() {
            Vec::new()
        } else {
            app.matcher.indices(&query, item)
        };
        let selected = row == app.selected;
        lines.push(path_line(item, &indices, width, selected));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

/// Render one result: muted parent path, bright final component, bold
/// highlighted match characters. Long paths are truncated on the left so
/// the most specific part stays visible.
fn path_line(item: &str, indices: &[u32], width: usize, selected: bool) -> Line<'static> {
    let chars: Vec<char> = item.chars().collect();
    let name_start = chars.iter().rposition(|&c| c == '/').map_or(0, |i| i + 1);
    let (skip, ellipsis) = if chars.len() > width && width > 1 {
        (chars.len() - (width - 1), true)
    } else {
        (0, false)
    };

    let base = if selected {
        Style::default().bg(SELECT_BG)
    } else {
        Style::default()
    };
    let mut spans = vec![if selected {
        Span::styled("▌ ", base.fg(ACCENT).bold())
    } else {
        Span::raw("  ")
    }];
    if ellipsis {
        spans.push(Span::styled("…", base.fg(MUTED)));
    }

    let mut hits = indices.iter().peekable();
    let mut run = String::new();
    let mut run_style = None;
    for (i, &c) in chars.iter().enumerate() {
        while hits.peek().is_some_and(|&&h| (h as usize) < i) {
            hits.next();
        }
        if i < skip {
            continue;
        }
        let is_hit = hits.peek().is_some_and(|&&h| h as usize == i);
        let style = if is_hit {
            base.fg(MATCH).add_modifier(Modifier::BOLD)
        } else if i < name_start {
            base.fg(MUTED)
        } else if selected {
            base.fg(Color::White).add_modifier(Modifier::BOLD)
        } else {
            base.fg(Color::Reset)
        };
        if run_style != Some(style) && !run.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut run), run_style.unwrap()));
        }
        run_style = Some(style);
        run.push(c);
    }
    if let Some(style) = run_style {
        spans.push(Span::styled(run, style));
    }
    let mut line = Line::from(spans);
    if selected {
        line = line.style(base);
    }
    line
}

fn render_preview(f: &mut Frame, app: &App, area: Rect) {
    let preview = app
        .preview
        .as_ref()
        .filter(|p| Some(p.path.as_path()) == app.selected_path().as_deref());

    let title = match preview {
        Some(p) if p.error.is_none() => Line::from(vec![
            Span::styled(" preview ", Style::default().fg(MUTED)),
            Span::styled(
                format!("{} dirs · {} files ", p.total_dirs, p.total_files),
                Style::default().fg(ACCENT),
            ),
        ]),
        _ => Line::from(Span::styled(" preview ", Style::default().fg(MUTED))),
    };
    let block = rounded(title);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let Some(p) = preview else {
        let msg = if app.matches.is_empty() {
            ""
        } else {
            "  loading…"
        };
        f.render_widget(
            Paragraph::new(Span::styled(msg, Style::default().fg(MUTED))),
            inner,
        );
        return;
    };
    if let Some(err) = &p.error {
        f.render_widget(
            Paragraph::new(Span::styled(
                format!("  {err}"),
                Style::default().fg(Color::Red),
            )),
            inner,
        );
        return;
    }
    if p.total_dirs + p.total_files == 0 {
        f.render_widget(
            Paragraph::new(Span::styled("  (empty)", Style::default().fg(MUTED))),
            inner,
        );
        return;
    }

    let height = inner.height as usize;
    let mut lines: Vec<Line> = p
        .dirs
        .iter()
        .map(|d| {
            Line::from(vec![
                Span::styled("  ▸ ", Style::default().fg(ACCENT)),
                Span::styled(format!("{d}/"), Style::default().fg(Color::Blue).bold()),
            ])
        })
        .chain(p.files.iter().map(|name| {
            Line::from(vec![
                Span::raw("    "),
                Span::styled(name.clone(), Style::default().fg(Color::Gray)),
            ])
        }))
        .take(height)
        .collect();
    let shown_total = p.total_dirs + p.total_files;
    if shown_total > height && height > 0 {
        lines.truncate(height - 1);
        lines.push(Line::from(Span::styled(
            format!("    … {} more", shown_total - (height - 1)),
            Style::default().fg(MUTED),
        )));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_status(f: &mut Frame, app: &App, area: Rect) {
    let (badge, badge_style) = match app.mode {
        Mode::Insert => (
            " INSERT ",
            Style::default().fg(Color::Black).bg(ACCENT).bold(),
        ),
        Mode::Normal => (
            " NORMAL ",
            Style::default().fg(Color::Black).bg(Color::Magenta).bold(),
        ),
    };
    let hints: &[(&str, &str)] = match app.mode {
        Mode::Insert => &[
            ("esc", "normal"),
            ("^j/^k", "move"),
            ("⏎", "jump"),
            ("^w/^u", "erase"),
            ("^r", "refresh"),
            ("alt-p", "preview"),
            ("^c", "quit"),
        ],
        Mode::Normal => &[
            ("j/k", "move"),
            ("gg/G", "top/bottom"),
            ("^d/^u", "half page"),
            ("i/a//", "insert"),
            ("⏎", "jump"),
            ("p", "preview"),
            ("q/esc", "quit"),
        ],
    };
    let mut spans = vec![Span::styled(badge, badge_style), Span::raw(" ")];
    if let Some(n) = &app.notice {
        spans.push(Span::styled(format!("{n}  "), Style::default().fg(ACCENT)));
    }
    for (i, (k, v)) in hints.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" · ", Style::default().fg(MUTED)));
        }
        spans.push(Span::styled(*k, Style::default().fg(Color::Gray).bold()));
        spans.push(Span::styled(format!(" {v}"), Style::default().fg(MUTED)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn display_root(root: &Path) -> String {
    if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
        if let Ok(rest) = root.strip_prefix(&home) {
            return if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~/{}", rest.display())
            };
        }
    }
    root.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn long_paths_truncate_on_the_left() {
        let line = path_line("aaaa/bbbb/cccc", &[], 8, false);
        assert_eq!(text(&line), "  …bb/cccc");
    }

    #[test]
    fn highlighted_chars_are_bold() {
        let line = path_line("src/app", &[4], 80, false);
        let bold: String = line
            .spans
            .iter()
            .filter(|s| s.style.add_modifier.contains(Modifier::BOLD))
            .map(|s| s.content.as_ref())
            .collect();
        assert_eq!(bold, "a");
    }
}
