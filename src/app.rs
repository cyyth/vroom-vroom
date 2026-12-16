//! Application state and vim-style key handling, independent of the
//! terminal so it can be unit-tested.

use std::collections::HashSet;
use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::Input;
use crate::matcher::{Match, Matcher};
use crate::preview::Preview;
use crate::walker::sort_dirs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Insert,
    Normal,
}

/// What the event loop should do after a key press.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Continue,
    Cancel,
    Select(PathBuf),
    Refresh,
}

pub struct App {
    pub root: PathBuf,
    /// Directories relative to `root`.
    pub items: Vec<String>,
    /// Ranked indices into `items` for the current query.
    pub matches: Vec<Match>,
    pub selected: usize,
    /// First visible row of the result list.
    pub offset: usize,
    /// Rows available to the result list (set by the renderer).
    pub list_height: usize,
    pub input: Input,
    pub mode: Mode,
    pub scanning: bool,
    pub show_preview: bool,
    pub preview: Option<Preview>,
    pub notice: Option<String>,
    pub matcher: Matcher,

    pending: Option<char>,
    // Stale-while-revalidate bookkeeping for the running scan.
    seeded: bool,
    known: HashSet<String>,
    fresh: Vec<String>,
    // Incremental filtering state.
    dirty: bool,
    items_generation: u64,
    last_generation: u64,
    last_query: String,
    last_count: usize,
}

impl App {
    pub fn new(root: PathBuf, cached: Option<Vec<String>>, show_preview: bool) -> Self {
        let mut app = Self {
            root,
            items: cached.unwrap_or_default(),
            matches: Vec::new(),
            selected: 0,
            offset: 0,
            list_height: 10,
            input: Input::default(),
            mode: Mode::Insert,
            scanning: false,
            show_preview,
            preview: None,
            notice: None,
            matcher: Matcher::new(),
            pending: None,
            seeded: false,
            known: HashSet::new(),
            fresh: Vec::new(),
            dirty: true,
            items_generation: 1,
            last_generation: 0,
            last_query: String::new(),
            last_count: 0,
        };
        app.refilter();
        app
    }

    /// Prepare for a new background scan. Items already on screen (from the
    /// cache or a previous scan) stay visible until the scan completes.
    pub fn begin_scan(&mut self) {
        self.scanning = true;
        self.seeded = !self.items.is_empty();
        self.known = if self.seeded {
            self.items.iter().cloned().collect()
        } else {
            HashSet::new()
        };
        self.fresh.clear();
    }

    /// Absorb a batch of freshly discovered directories.
    pub fn on_batch(&mut self, batch: Vec<String>) {
        for dir in batch {
            if !self.seeded || self.known.insert(dir.clone()) {
                self.items.push(dir.clone());
            }
            self.fresh.push(dir);
        }
        self.dirty = true;
    }

    /// The scan finished: replace the list with the authoritative, sorted
    /// result (which the caller can then persist from `items`).
    pub fn on_scan_done(&mut self) {
        self.scanning = false;
        let mut fresh = std::mem::take(&mut self.fresh);
        sort_dirs(&mut fresh);
        let mut current = self.items.clone();
        sort_dirs(&mut current);
        if fresh != self.items {
            if fresh != current {
                self.notice = Some(format!("{} directories indexed", fresh.len()));
            }
            self.items = fresh;
            self.items_generation += 1;
            self.dirty = true;
        }
        self.known = HashSet::new();
        self.refilter();
    }

    pub fn query(&self) -> String {
        self.input.text()
    }

    pub fn selected_item(&self) -> Option<&str> {
        self.matches
            .get(self.selected)
            .map(|m| self.items[m.idx as usize].as_str())
    }

    pub fn selected_path(&self) -> Option<PathBuf> {
        self.selected_item().map(|rel| self.root.join(rel))
    }

    /// Recompute matches if the query or item list changed. Extending the
    /// query only re-scores previous matches; appended items are scored
    /// incrementally.
    pub fn refilter(&mut self) {
        let query = self.query();
        let query_changed = query != self.last_query;
        if !self.dirty && !query_changed {
            return;
        }
        let keep = self.selected_item().map(str::to_owned);

        if query.trim().is_empty() {
            self.matches = (0..self.items.len() as u32)
                .map(|idx| Match { idx, score: 0 })
                .collect();
        } else {
            let incremental = self.items_generation == self.last_generation
                && !self.last_query.trim().is_empty()
                && query.starts_with(&self.last_query)
                && !query.contains('!');
            if incremental {
                let prev = self.matches.iter().map(|m| m.idx);
                let appended = self.last_count as u32..self.items.len() as u32;
                let candidates: Vec<u32> = prev.chain(appended).collect();
                self.matches = self.matcher.rank(&query, &self.items, candidates);
            } else {
                self.matches = self.matcher.rank_all(&query, &self.items);
            }
        }

        if query_changed {
            self.selected = 0;
            self.offset = 0;
        } else if let Some(keep) = keep {
            self.selected = self
                .matches
                .iter()
                .position(|m| self.items[m.idx as usize] == keep)
                .unwrap_or(self.selected);
        }
        self.clamp_selection();

        self.last_query = query;
        self.last_count = self.items.len();
        self.last_generation = self.items_generation;
        self.dirty = false;
    }

    fn clamp_selection(&mut self) {
        if self.matches.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.matches.len() {
            self.selected = self.matches.len() - 1;
        }
        self.scroll_into_view();
    }

    /// Adjust `offset` so the selection is visible.
    pub fn scroll_into_view(&mut self) {
        let h = self.list_height.max(1);
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if self.selected >= self.offset + h {
            self.offset = self.selected + 1 - h;
        }
        let max_offset = self.matches.len().saturating_sub(h);
        self.offset = self.offset.min(max_offset);
    }

    pub fn move_by(&mut self, delta: isize) {
        if self.matches.is_empty() {
            return;
        }
        let last = self.matches.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
        self.scroll_into_view();
    }

    fn half_page(&self) -> isize {
        (self.list_height / 2).max(1) as isize
    }

    fn page(&self) -> isize {
        self.list_height.max(1) as isize
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        // Bindings shared by both modes.
        match key.code {
            KeyCode::Char('c') if ctrl => return Action::Cancel,
            KeyCode::Char('r') if ctrl => return Action::Refresh,
            KeyCode::Char('p') if alt => {
                self.show_preview = !self.show_preview;
                return Action::Continue;
            }
            KeyCode::Enter => {
                return match self.selected_path() {
                    Some(p) => Action::Select(p),
                    None => Action::Continue,
                };
            }
            KeyCode::Up => return self.nav(-1),
            KeyCode::Down => return self.nav(1),
            KeyCode::Char('p' | 'k') if ctrl => return self.nav(-1),
            KeyCode::Char('n' | 'j') if ctrl => return self.nav(1),
            KeyCode::PageUp => return self.nav(-self.page()),
            KeyCode::PageDown => return self.nav(self.page()),
            _ => {}
        }

        match self.mode {
            Mode::Insert => self.insert_key(key, ctrl, alt),
            Mode::Normal => self.normal_key(key, ctrl),
        }
        .unwrap_or_else(|| {
            self.refilter();
            Action::Continue
        })
    }

    fn nav(&mut self, delta: isize) -> Action {
        self.pending = None;
        self.move_by(delta);
        Action::Continue
    }

    fn insert_key(&mut self, key: KeyEvent, ctrl: bool, alt: bool) -> Option<Action> {
        let i = &mut self.input;
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                i.left();
                i.clamp_normal();
            }
            KeyCode::Char('w') if ctrl => i.delete_word(),
            KeyCode::Char('u') if ctrl => i.delete_to_start(),
            KeyCode::Char('a') if ctrl => i.home(),
            KeyCode::Char('e') if ctrl => i.end(),
            KeyCode::Char('b') if ctrl => i.left(),
            KeyCode::Char('f') if ctrl => i.right(),
            KeyCode::Char('h') if ctrl => i.backspace(),
            KeyCode::Char(c) if !ctrl && !alt => i.insert(c),
            KeyCode::Backspace if ctrl || alt => i.delete_word(),
            KeyCode::Backspace => i.backspace(),
            KeyCode::Delete => i.delete(),
            KeyCode::Left => i.left(),
            KeyCode::Right => i.right(),
            KeyCode::Home => i.home(),
            KeyCode::End => i.end(),
            _ => {}
        }
        None
    }

    fn normal_key(&mut self, key: KeyEvent, ctrl: bool) -> Option<Action> {
        let pending = self.pending.take();
        if ctrl {
            return match key.code {
                KeyCode::Char('d') => Some(self.nav(self.half_page())),
                KeyCode::Char('u') => Some(self.nav(-self.half_page())),
                KeyCode::Char('f') => Some(self.nav(self.page())),
                KeyCode::Char('b') => Some(self.nav(-self.page())),
                _ => None,
            };
        }
        let KeyCode::Char(c) = key.code else {
            return match key.code {
                KeyCode::Esc => Some(Action::Cancel),
                KeyCode::Left => {
                    self.input.left();
                    None
                }
                KeyCode::Right => {
                    self.input.right();
                    self.input.clamp_normal();
                    None
                }
                KeyCode::Home => {
                    self.input.home();
                    None
                }
                KeyCode::End => {
                    self.input.end();
                    self.input.clamp_normal();
                    None
                }
                _ => None,
            };
        };

        match (pending, c) {
            (Some('g'), 'g') => return Some(self.nav(isize::MIN / 2)),
            (Some('c'), 'c') | (None, 'S') => {
                self.input.clear();
                self.mode = Mode::Insert;
            }
            (_, 'g') | (_, 'c') => self.pending = Some(c),
            (_, 'q') => return Some(Action::Cancel),
            (_, 'j') => return Some(self.nav(1)),
            (_, 'k') => return Some(self.nav(-1)),
            (_, 'G') => return Some(self.nav(isize::MAX / 2)),
            (_, 'p') => self.show_preview = !self.show_preview,
            (_, 'i') => self.mode = Mode::Insert,
            (_, 'a') => {
                self.input.right();
                self.mode = Mode::Insert;
            }
            (_, 'I') => {
                self.input.home();
                self.mode = Mode::Insert;
            }
            (_, 'A' | '/') => {
                self.input.end();
                self.mode = Mode::Insert;
            }
            (_, 'h') => self.input.left(),
            (_, 'l') => {
                self.input.right();
                self.input.clamp_normal();
            }
            (_, '0' | '^') => self.input.home(),
            (_, '$') => {
                self.input.end();
                self.input.clamp_normal();
            }
            (_, 'w') => {
                self.input.word_forward();
                self.input.clamp_normal();
            }
            (_, 'b') => self.input.word_backward(),
            (_, 'x') => {
                self.input.delete();
                self.input.clamp_normal();
            }
            (_, 'D') => {
                self.input.delete_to_end();
                self.input.clamp_normal();
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn typed(app: &mut App, s: &str) {
        for c in s.chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
    }

    fn app(items: &[&str]) -> App {
        let items = items.iter().map(|s| s.to_string()).collect();
        App::new(PathBuf::from("/r"), Some(items), true)
    }

    #[test]
    fn typing_filters_and_enter_selects() {
        let mut a = app(&["alpha", "beta", "gamma/delta"]);
        typed(&mut a, "dlt");
        assert_eq!(a.matches.len(), 1);
        assert_eq!(
            a.handle_key(key(KeyCode::Enter)),
            Action::Select(PathBuf::from("/r/gamma/delta"))
        );
    }

    #[test]
    fn esc_enters_normal_mode_then_cancels() {
        let mut a = app(&["a"]);
        assert_eq!(a.handle_key(key(KeyCode::Esc)), Action::Continue);
        assert_eq!(a.mode, Mode::Normal);
        assert_eq!(a.handle_key(key(KeyCode::Esc)), Action::Cancel);
        assert_eq!(a.handle_key(ctrl('c')), Action::Cancel);
    }

    #[test]
    fn vim_navigation() {
        let mut a = app(&["a", "b", "c", "d"]);
        a.handle_key(key(KeyCode::Esc));
        a.handle_key(key(KeyCode::Char('j')));
        a.handle_key(key(KeyCode::Char('j')));
        assert_eq!(a.selected, 2);
        a.handle_key(key(KeyCode::Char('k')));
        assert_eq!(a.selected, 1);
        a.handle_key(key(KeyCode::Char('G')));
        assert_eq!(a.selected, 3);
        a.handle_key(key(KeyCode::Char('g')));
        a.handle_key(key(KeyCode::Char('g')));
        assert_eq!(a.selected, 0);
        // `j` in normal mode never types into the query.
        assert!(a.input.is_empty());
        a.handle_key(key(KeyCode::Char('q')));
    }

    #[test]
    fn ctrl_j_k_navigate_in_insert_mode() {
        let mut a = app(&["a", "b"]);
        a.handle_key(ctrl('j'));
        assert_eq!(a.selected, 1);
        a.handle_key(ctrl('k'));
        assert_eq!(a.selected, 0);
        assert_eq!(a.mode, Mode::Insert);
    }

    #[test]
    fn normal_mode_editing() {
        let mut a = app(&["a"]);
        typed(&mut a, "abc");
        a.handle_key(key(KeyCode::Esc));
        a.handle_key(key(KeyCode::Char('x')));
        assert_eq!(a.query(), "ab");
        a.handle_key(key(KeyCode::Char('c')));
        a.handle_key(key(KeyCode::Char('c')));
        assert_eq!(a.query(), "");
        assert_eq!(a.mode, Mode::Insert);
    }

    #[test]
    fn q_cancels_only_in_normal_mode() {
        let mut a = app(&["a"]);
        assert_eq!(a.handle_key(key(KeyCode::Char('q'))), Action::Continue);
        assert_eq!(a.query(), "q");
        a.handle_key(key(KeyCode::Esc));
        assert_eq!(a.handle_key(key(KeyCode::Char('q'))), Action::Cancel);
    }

    #[test]
    fn stale_while_revalidate_merges_and_replaces() {
        let mut a = app(&["old", "kept"]);
        a.begin_scan();
        a.on_batch(vec!["kept".into(), "new".into()]);
        a.refilter();
        // While scanning, new dirs appear but stale ones are still shown.
        assert_eq!(a.items.len(), 3);
        a.on_scan_done();
        assert_eq!(a.items, ["kept", "new"]);
        assert!(!a.scanning);
    }

    #[test]
    fn incremental_filter_matches_full_filter() {
        let items: Vec<String> = (0..200).map(|i| format!("dir{i}/sub{}", i % 7)).collect();
        let mut a = App::new(PathBuf::from("/"), Some(items.clone()), false);
        typed(&mut a, "d1");
        typed(&mut a, "s3");
        let mut fresh = Matcher::new();
        assert_eq!(a.matches, fresh.rank_all("d1s3", &items));
    }
}
