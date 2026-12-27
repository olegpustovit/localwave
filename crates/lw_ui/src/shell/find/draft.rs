//! Keep completed filters out of the editor without losing them in the worker request.
use crate::browse::{Query, query_tokens};

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Draft {
    pub text: Query,
    filters: Query,
}

fn filter(token: &str) -> bool {
    if let Some((key, value)) = token.split_once(':') {
        if key.eq_ignore_ascii_case("year") {
            let digits = value.trim_end_matches(['s', 'S']);
            return !digits.is_empty()
                && digits.len() <= 4
                && digits.bytes().all(|c| c.is_ascii_digit());
        }
        return ["by", "remix", "genre"]
            .iter()
            .any(|kind| key.eq_ignore_ascii_case(kind))
            && if let Some(value) = value.strip_prefix('"') {
                value
                    .strip_suffix('"')
                    .is_some_and(|value| !value.trim().is_empty())
            } else {
                !value.is_empty()
            }
            || ["is:remix", "is:lyrics"]
                .iter()
                .any(|filter| token.eq_ignore_ascii_case(filter));
    }
    let digits = token.trim_end_matches(['s', 'S']);
    (digits.len() != token.len()
        && matches!(digits.len(), 2 | 4)
        && digits.ends_with('0')
        && digits.bytes().all(|c| c.is_ascii_digit()))
        || ["offline", "unplayed", "flac", "mp3", "m4a"]
            .iter()
            .any(|key| token.eq_ignore_ascii_case(key))
}

impl Draft {
    pub fn from_query(query: Query) -> Self {
        Self::default().read(query, true).unwrap_or(Self {
            text: query,
            filters: Query::default(),
        })
    }

    pub fn intent(self, text: Query, palette: bool) -> crate::Intent {
        if !self.filters.as_str().is_empty()
            || query_tokens(text.as_str()).any(|(word, _)| filter(word))
        {
            crate::Intent::EditFind { text, palette }
        } else if palette {
            crate::Intent::CommandQuery(text)
        } else {
            crate::Intent::Search(text)
        }
    }

    pub fn edit(self, text: Query) -> Option<(Self, Query)> {
        let next = self.read(text, false)?;
        let query = next.query()?;
        Some((next, query))
    }

    fn read(mut self, text: Query, finish: bool) -> Option<Self> {
        self.text = text;
        let mut plain = Query::default();
        let mut committed = false;
        for (word, done) in query_tokens(text.as_str()) {
            if (done || finish) && filter(word) {
                committed = true;
                if !query_tokens(self.filters.as_str())
                    .any(|(old, _)| old.eq_ignore_ascii_case(word))
                    && !self.filters.append(word)
                {
                    return None;
                }
            } else if !plain.append(word) {
                return None;
            }
        }
        if committed {
            self.text = plain;
        }
        Some(self)
    }

    fn query(self) -> Option<Query> {
        let mut query = self.filters;
        (self.text.as_str().trim().is_empty() || query.append(self.text.as_str())).then_some(query)
    }

    pub fn remove_last(mut self) -> Option<(Self, Query)> {
        let (last, _) = query_tokens(self.filters.as_str()).last()?;
        self.filters = Query::new(
            self.filters.as_str()[..self.filters.as_str().len() - last.len()].trim_end(),
        )?;
        Some((self, self.query()?))
    }
}

pub(super) fn custom_filters(query: &Query) -> impl Iterator<Item = (&str, &str, &str)> {
    query_tokens(query.as_str()).filter_map(|(token, _)| {
        let (kind, value) = token.split_once(':').unwrap_or((token, token));
        if (kind.eq_ignore_ascii_case("is") || !filter(token))
            || !["by", "remix", "genre", "year", "mp3", "m4a"]
                .iter()
                .any(|key| kind.eq_ignore_ascii_case(key))
        {
            return None;
        }
        Some((token, kind, value.trim_matches('"')))
    })
}

pub(super) fn remove(query: &Query, token: &str) -> Option<Query> {
    let mut next = Query::default();
    for (word, _) in query_tokens(query.as_str()) {
        if !word.eq_ignore_ascii_case(token) && !next.append(word) {
            return None;
        }
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_preset_does_not_remove_words_inside_a_quoted_credit() {
        let query = Query::new("by:\"One Offline Ensemble\"").unwrap();
        assert!(!query.has_token("offline"));
        let with_filter = query.toggle_token("offline").unwrap();
        assert_eq!(with_filter.as_str(), "by:\"One Offline Ensemble\" offline");
        assert!(with_filter.has_token("offline"));
        assert_eq!(with_filter.toggle_token("offline"), Some(query));
    }

    #[test]
    fn live_filters_keep_growing_then_move_to_the_band() {
        let (live, query) = Draft::default()
            .edit(Query::new("été by:\"Daft Punk\"").unwrap())
            .unwrap();
        assert_eq!(live.text, query);
        let (done, query) = live
            .edit(Query::new("été by:\"Daft Punk\" ").unwrap())
            .unwrap();
        assert_eq!(done.text.as_str(), "été");
        assert_eq!(query.as_str(), "by:\"Daft Punk\" été");
        assert_eq!(
            custom_filters(&query).next(),
            Some(("by:\"Daft Punk\"", "by", "Daft Punk"))
        );
        let (done, query) = done.edit(Query::default()).unwrap();
        assert_eq!(query.as_str(), "by:\"Daft Punk\"");
        assert_eq!(done.remove_last().unwrap().1, Query::default());
    }
}
