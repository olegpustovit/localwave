//! Cache lyric matches for the current text and query, preserving the original UTF-8 ranges.
use crate::browse::Query;

#[derive(Default)]
pub(super) struct Matches {
    query: Option<Query>,
    pub(super) rows: Vec<(usize, u32, u32)>,
    pub(super) selected: usize,
    pub(super) pending: bool,
}

impl Matches {
    pub(super) fn invalidate(&mut self) {
        self.query = None;
        self.rows.clear();
        self.selected = 0;
        self.pending = false;
    }

    pub(super) fn refresh<'a>(
        &mut self,
        query: Query,
        lines: impl Iterator<Item = &'a str>,
        active: usize,
    ) {
        if self.query == Some(query) {
            return;
        }
        self.invalidate();
        self.query = Some(query);
        let query = query.as_str().trim();
        if query.is_empty() {
            return;
        }
        let mut matcher = Matcher::new(query);
        for (row, line) in lines.enumerate() {
            matcher.scan(crate::clip(line), |start, end| {
                self.rows.push((row, start, end))
            });
        }
        self.selected = self
            .rows
            .iter()
            .position(|&(row, ..)| row >= active)
            .unwrap_or(0);
        self.pending = !self.rows.is_empty();
    }
}

fn fold(c: char) -> impl Iterator<Item = char> {
    if c == '’' { '\'' } else { c }.to_lowercase()
}

struct Matcher {
    needle: Vec<char>,
    prefix: Vec<usize>,
    starts: Vec<Option<u32>>,
    #[cfg(test)]
    comparisons: usize,
}

impl Matcher {
    fn new(query: &str) -> Self {
        let needle: Vec<_> = query.chars().flat_map(fold).collect();
        let mut prefix = vec![0; needle.len()];
        let mut matched = 0;
        for i in 1..needle.len() {
            while matched > 0 && needle[i] != needle[matched] {
                matched = prefix[matched - 1];
            }
            if needle[i] == needle[matched] {
                matched += 1;
            }
            prefix[i] = matched;
        }
        Self {
            starts: vec![None; needle.len()],
            needle,
            prefix,
            #[cfg(test)]
            comparisons: 0,
        }
    }

    fn scan(&mut self, line: &str, mut emit: impl FnMut(u32, u32)) {
        let mut matched = 0;
        let mut next = 0;
        for (byte, ch) in line.char_indices() {
            let mut folded = fold(ch).peekable();
            let mut start = Some(byte as u32);
            while let Some(c) = folded.next() {
                self.starts[next] = start.take();
                next += 1;
                if next == self.needle.len() {
                    next = 0;
                }
                loop {
                    #[cfg(test)]
                    {
                        self.comparisons += 1;
                    }
                    if self.needle[matched] == c {
                        matched += 1;
                        break;
                    }
                    if matched == 0 {
                        break;
                    }
                    matched = self.prefix[matched - 1];
                }
                if matched == self.needle.len() {
                    // A case fold can expand one scalar. Match only whole source scalars.
                    if folded.peek().is_none()
                        && let Some(start) = self.starts[next]
                    {
                        emit(start, (byte + ch.len_utf8()) as u32);
                        matched = 0;
                    } else {
                        matched = self.prefix[matched - 1];
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_search_in_maximum_size_lyrics_has_linear_work() {
        let input = format!("{}\n", "a".repeat(1023)).repeat(256);
        let query = format!("{}b", "a".repeat(511));
        let lw_core::discovery::Lyrics::Plain(text) =
            lw_core::discovery::parse_lyrics(input.as_bytes()).unwrap()
        else {
            panic!("expected plain lyrics");
        };
        assert!(Query::new(&query).is_some());
        let mut matcher = Matcher::new(&query);
        for line in text.lines() {
            matcher.scan(crate::clip(line), |_, _| panic!("query has no exact match"));
        }
        assert!(matcher.comparisons <= 2 * text.len());
    }

    #[test]
    fn find_keeps_utf8_boundaries_and_skips_unchanged_queries() {
        let mut found = Matches::default();
        let text = "ÉLAN élan ’ÉLAN’";
        let query = Query::new("élan").unwrap();
        found.refresh(query, std::iter::once(text), 0);
        let snippets: Vec<_> = found
            .rows
            .iter()
            .map(|&(_, a, b)| &text[a as usize..b as usize])
            .collect();
        assert_eq!(snippets, ["ÉLAN", "élan", "ÉLAN"]);
        found.refresh(
            query,
            std::iter::from_fn(|| panic!("unchanged Find rescanned lyrics")),
            0,
        );
        found.invalidate();
        found.refresh(query, std::iter::once("No match"), 0);
        assert!(found.rows.is_empty());
        found.refresh(Query::new("i").unwrap(), std::iter::once("İ i"), 0);
        assert_eq!(found.rows, [(0, 3, 4)]);
        found.refresh(Query::new("i\u{307}").unwrap(), std::iter::once("İ i"), 0);
        assert_eq!(found.rows, [(0, 0, 2)]);
        found.refresh(Query::new("d'aaa").unwrap(), std::iter::once("D’aaaaaa"), 0);
        assert_eq!(found.rows, [(0, 0, 7)]);
    }
}
