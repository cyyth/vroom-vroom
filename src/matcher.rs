//! fzf-style fuzzy matching on top of `nucleo-matcher`.
//!
//! Smart case (lower-case query matches case-insensitively), path-aware
//! scoring bonuses, space-separated multi-term queries and the usual fzf
//! operators (`^prefix`, `suffix$`, `'exact`, `!negate`).

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher as Nucleo, Utf32Str};

/// A matching item: index into the item list and its score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub idx: u32,
    pub score: u32,
}

pub struct Matcher {
    nucleo: Nucleo,
    buf: Vec<char>,
}

impl Default for Matcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Matcher {
    pub fn new() -> Self {
        Self {
            nucleo: Nucleo::new(Config::DEFAULT.match_paths()),
            buf: Vec::new(),
        }
    }

    fn pattern(query: &str) -> Pattern {
        Pattern::parse(query, CaseMatching::Smart, Normalization::Smart)
    }

    /// Rank `candidates` (indices into `items`) against `query`, best first.
    /// Ties prefer shorter paths, then the original order.
    pub fn rank<I>(&mut self, query: &str, items: &[String], candidates: I) -> Vec<Match>
    where
        I: IntoIterator<Item = u32>,
    {
        let pattern = Self::pattern(query);
        let mut out: Vec<Match> = candidates
            .into_iter()
            .filter_map(|idx| {
                let hay = Utf32Str::new(&items[idx as usize], &mut self.buf);
                pattern
                    .score(hay, &mut self.nucleo)
                    .map(|score| Match { idx, score })
            })
            .collect();
        out.sort_unstable_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| {
                    items[a.idx as usize]
                        .len()
                        .cmp(&items[b.idx as usize].len())
                })
                .then_with(|| a.idx.cmp(&b.idx))
        });
        out
    }

    /// Rank every item in `items`.
    pub fn rank_all(&mut self, query: &str, items: &[String]) -> Vec<Match> {
        self.rank(query, items, 0..items.len() as u32)
    }

    /// Character indices in `item` matched by `query`, sorted and unique.
    pub fn indices(&mut self, query: &str, item: &str) -> Vec<u32> {
        let pattern = Self::pattern(query);
        let mut indices = Vec::new();
        let hay = Utf32Str::new(item, &mut self.buf);
        pattern.indices(hay, &mut self.nucleo, &mut indices);
        indices.sort_unstable();
        indices.dedup();
        indices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_query_matches_everything_in_order() {
        let it = items(&["a", "b", "c"]);
        let m = Matcher::new().rank_all("", &it);
        assert_eq!(m.iter().map(|m| m.idx).collect::<Vec<_>>(), [0, 1, 2]);
    }

    #[test]
    fn smart_case() {
        let it = items(&["Projects", "projects-old"]);
        let mut m = Matcher::new();
        assert_eq!(m.rank_all("proj", &it).len(), 2);
        let upper = m.rank_all("Proj", &it);
        assert_eq!(upper.len(), 1);
        assert_eq!(upper[0].idx, 0);
    }

    #[test]
    fn indices_are_char_positions() {
        let mut m = Matcher::new();
        assert_eq!(m.indices("sr", "src"), [0, 1]);
        assert_eq!(m.indices("é", "café"), [3]);
    }
}
