//! Ranked, per-letter catalog search. The catalog prepares an index once per library snapshot.
use super::{
    Discovery, DiscoverySearch, Library, ReleaseKind, Route, SearchHit, normalize, unique, various,
};
use lw_core::{
    FileAvailability,
    discovery::{Lyrics, alphabetical_key},
};
use std::{cmp::Reverse, collections::HashMap, sync::Arc};

const TYPO: i32 = 16;
const SMALL: &[&str] = &["the", "and", "ft", "feat", "featuring", "with", "by"];

fn variants(word: &str) -> &[&str] {
    match word {
        "bros" | "brothers" => &["bros", "brothers"],
        "pt" | "part" => &["pt", "part"],
        "vol" | "volume" => &["vol", "volume"],
        "mr" | "mister" => &["mr", "mister"],
        "st" | "saint" | "street" => &["st", "saint", "street"],
        "dj" | "deejay" => &["dj", "deejay"],
        "jr" | "junior" => &["jr", "junior"],
        "vs" | "versus" => &["vs", "versus"],
        _ => &[],
    }
}

fn terms(text: &str) -> Vec<&str> {
    let words: Vec<_> = text.split_whitespace().collect();
    let main: Vec<_> = words
        .iter()
        .copied()
        .filter(|word| !SMALL.contains(word))
        .collect();
    let mut result = if main.is_empty() { words } else { main };
    for word in &mut result {
        if *word == "remixes" {
            *word = "remix";
        }
    }
    result
}

fn whole(words: &[&str]) -> String {
    words
        .iter()
        .map(|word| variants(word).get(1).copied().unwrap_or(word))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Default)]
pub(super) struct Index {
    items: Vec<SearchHit>,
    posts: HashMap<String, (u32, Vec<(usize, i32)>)>,
    artist_names: Vec<String>,
    release_names: Vec<String>,
    release_heads: Vec<String>,
    song_names: Vec<String>,
    song_heads: Vec<String>,
    artist_order: Vec<String>,
    release_order: Vec<(String, String, i64)>,
    song_order: Vec<String>,
}

fn fit_name(name: &str) -> String {
    whole(&terms(&normalize(name)))
}

fn song_name(title: &str) -> String {
    if let Some((start, end)) = title.match_indices(['(', '[']).find_map(|(start, _)| {
        let tail = &title[start + 1..];
        let end = tail.find([')', ']'])?;
        let feature = tail[..end]
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()?;
        ["feat", "ft", "with"]
            .iter()
            .any(|tag| feature.eq_ignore_ascii_case(tag))
            .then_some((title[..start].trim_end().len(), start + 2 + end))
    }) {
        return fit_name(&format!("{}{}", &title[..start], &title[end..]));
    }
    fit_name(title)
}

fn head_name(title: &str) -> String {
    let head = title.match_indices(['(', '[']).find_map(|(at, _)| {
        let head = title[..at].trim_end();
        (!head.is_empty()).then_some(head)
    });
    fit_name(head.unwrap_or(title))
}

impl Index {
    fn add(
        &mut self,
        hit: SearchHit,
        title: &str,
        fields: impl IntoIterator<Item = (i32, String)>,
    ) {
        let title_key = normalize(title);
        let index = self.items.len();
        self.items.push(hit);
        for (cost, text) in std::iter::once((0, title_key)).chain(fields) {
            for word in text.split_whitespace() {
                for word in std::iter::once(word).chain(
                    variants(word)
                        .iter()
                        .copied()
                        .filter(|other| *other != word),
                ) {
                    self.posts
                        .entry(word.to_owned())
                        .or_insert_with(|| (letters(word), Vec::new()))
                        .1
                        .push((index, cost));
                }
            }
            if cost == 1 || matches!(hit, SearchHit::Artist(_)) {
                let joined = text.replace(' ', "");
                if joined != text {
                    let joined = format!("+{joined}");
                    let mask = letters(&joined);
                    self.posts
                        .entry(joined)
                        .or_insert_with(|| (mask, Vec::new()))
                        .1
                        .push((index, cost));
                }
            }
        }
    }

    pub(super) fn new(library: &Library, data: &Discovery) -> Self {
        let mut out = Self {
            artist_names: library.artists.iter().map(|a| fit_name(&a.title)).collect(),
            release_names: library.albums.iter().map(|a| fit_name(&a.title)).collect(),
            release_heads: library.albums.iter().map(|a| head_name(&a.title)).collect(),
            song_names: (0..library.len())
                .map(|i| song_name(library.row(i).title))
                .collect(),
            song_heads: (0..library.len())
                .map(|i| head_name(library.row(i).title))
                .collect(),
            artist_order: library
                .artists
                .iter()
                .map(|a| alphabetical_key(&a.title))
                .collect(),
            release_order: library
                .albums
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let credit = library.row(a.rows[0]).album_artist;
                    (
                        alphabetical_key(&a.title),
                        alphabetical_key(credit),
                        data.releases[i].year.unwrap_or(0),
                    )
                })
                .collect(),
            song_order: (0..library.len())
                .map(|i| alphabetical_key(library.row(i).title))
                .collect(),
            ..Self::default()
        };
        let people: Vec<_> = library
            .artists
            .iter()
            .map(|artist| normalize(&artist.title))
            .collect();
        for (index, artist) in library.artists.iter().enumerate() {
            if !various(&artist.title) {
                out.add(SearchHit::Artist(index), &artist.title, []);
            }
        }
        for (index, album) in library.albums.iter().enumerate() {
            out.add(
                SearchHit::Release(index),
                &album.title,
                data.releases[index]
                    .artists
                    .iter()
                    .filter(|i| !various(&library.artists[**i].title))
                    .map(|i| (1, people[*i].clone())),
            );
        }
        for (row, credit) in data.credits.iter().enumerate() {
            let song = library.row(row);
            let fields = credit
                .artists
                .iter()
                .chain(&credit.remixers)
                .map(|p| (1, people[*p].clone()))
                .chain(std::iter::once((3, normalize(song.album))))
                .chain((!credit.remixers.is_empty()).then(|| (1, "!remix".into())));
            out.add(SearchHit::Song(row), song.title, fields);
        }
        out
    }

    fn names(&self, hit: SearchHit) -> (&str, &str) {
        match hit {
            SearchHit::Artist(i) => (&self.artist_names[i], &self.artist_names[i]),
            SearchHit::Release(i) => (&self.release_names[i], &self.release_heads[i]),
            SearchHit::Song(i) => (&self.song_names[i], &self.song_heads[i]),
            _ => unreachable!(),
        }
    }

    fn scan(
        &self,
        words: &[&str],
        loose: bool,
        credits: &[super::SongCredits],
        cancelled: &impl Fn() -> bool,
    ) -> Vec<(SearchHit, i32, bool)> {
        if words.is_empty() {
            return Vec::new();
        }
        let mut total = vec![0; self.items.len()];
        let mut typo = vec![false; self.items.len()];
        let mut odd: Vec<u8> = vec![0; self.items.len()];
        let mut best = vec![i32::MAX; self.items.len()];
        for (index, word) in words.iter().enumerate() {
            best.fill(i32::MAX);
            let last = index + 1 == words.len();
            let mask = letters(word);
            let slack = slack(word.encode_utf16().count(), loose) as u32;
            for (n, (known, (known_mask, items))) in self.posts.iter().enumerate() {
                if n % 64 == 0 && cancelled() {
                    return Vec::new();
                }
                let cost = if known == "!remix" {
                    (*word == "remix").then_some(0)
                } else if (mask & !known_mask).count_ones() <= slack {
                    fit(word, known, last, loose)
                } else {
                    None
                };
                let Some(cost) = cost else {
                    continue;
                };
                for (item, weight) in items {
                    if known == "!remix"
                        && let SearchHit::Song(row) = self.items[*item]
                        && !credits[row].remixers.iter().any(|i| {
                            self.artist_names[*i].split_whitespace().any(|name| {
                                words.iter().any(|q| {
                                    *q != "remix"
                                        && fit(q, name, true, false).is_some_and(|cost| cost < 2)
                                })
                            })
                        })
                    {
                        continue;
                    }
                    best[*item] = best[*item].min(cost + weight);
                }
            }
            for (item, cost) in best.iter().copied().enumerate() {
                if cost == i32::MAX {
                    total[item] = i32::MAX;
                } else if total[item] != i32::MAX {
                    total[item] += cost;
                    if cost >= TYPO {
                        typo[item] = true;
                        if self.posts.contains_key(*word) {
                            odd[item] = odd[item].saturating_add(1);
                        }
                    }
                }
            }
        }
        let query = whole(words);
        let typed = words.join(" ");
        let starts = |name: &str| {
            name.match_indices(&query)
                .chain(name.match_indices(&typed))
                .any(|(at, _)| at == 0 || name.as_bytes()[at - 1] == b' ')
        };
        self.items
            .iter()
            .enumerate()
            .filter_map(|(i, &hit)| {
                let (name, head) = self.names(hit);
                if total[i] == i32::MAX || odd[i] > 1 {
                    return None;
                }
                let last = words.len() == 1;
                let near_head = fit(
                    words[0],
                    head.split_whitespace().next().unwrap_or(""),
                    last,
                    loose,
                )
                .is_some();
                let reward = if typo[i] {
                    if edit_distance(&query, head, slack(query.chars().count(), loose), false)
                        .is_some()
                    {
                        4
                    } else if near_head {
                        2
                    } else if words.iter().enumerate().any(|(i, q)| {
                        head.split_whitespace()
                            .any(|w| fit(q, w, i + 1 == words.len(), loose).is_some())
                    }) {
                        0
                    } else {
                        -3
                    }
                } else if name == query {
                    4
                } else if head == query {
                    3
                } else if starts(head)
                    || (name.len() < query.len()
                        && !name.is_empty()
                        && name.split_whitespace().all(|word| words.contains(&word)))
                {
                    2
                } else if starts(name) {
                    1
                } else {
                    0
                };
                Some((hit, total[i] - reward, typo[i]))
            })
            .collect()
    }
}

fn letters(word: &str) -> u32 {
    word.encode_utf16()
        .fold(0, |mask, c| mask | (1 << (c % 31)))
}

fn similar_names(
    index: &Index,
    word: &str,
    cancelled: &impl Fn() -> bool,
) -> Vec<(SearchHit, i32, bool)> {
    fn pairs(text: &str) -> std::collections::HashSet<(char, char)> {
        let letters = text.chars().filter(|c| *c != ' ');
        letters.clone().zip(letters.skip(1)).collect()
    }
    let mine = pairs(word);
    if mine.len() <= 3 {
        return Vec::new();
    }
    let size = word.chars().count();
    let mut hits = index
        .items
        .iter()
        .enumerate()
        .take_while(|(i, _)| i % 64 != 0 || !cancelled())
        .filter_map(|(_, &hit)| {
            let (_, head) = index.names(hit);
            if head.chars().filter(|c| *c != ' ').count().abs_diff(size) * 4 > size {
                return None;
            }
            let them = pairs(head);
            let closeness =
                2.0 * mine.intersection(&them).count() as f32 / (mine.len() + them.len()) as f32;
            (closeness > 0.55).then(|| (hit, (80.0 - 50.0 * closeness).round() as i32, true))
        })
        .collect::<Vec<_>>();
    if let Some(best) = hits.iter().map(|(_, cost, _)| *cost).min() {
        hits.retain(|(_, cost, _)| *cost <= best + 4);
    }
    hits
}

fn lyric_hits(
    library: &Library,
    permitted: &[bool],
    words: &[&str],
    strict: bool,
    cancelled: &impl Fn() -> bool,
) -> Vec<(SearchHit, i32, bool)> {
    if words.iter().map(|word| word.chars().count()).sum::<usize>() < 4 {
        return Vec::new();
    }
    let phrase = words.join(" ");
    let mut hits = Vec::new();
    for (id, lyrics) in &library.discovery.lyrics {
        if cancelled() {
            return Vec::new();
        }
        let Some(row) = library.by_id.get(id).copied().filter(|row| permitted[*row]) else {
            continue;
        };
        let mut add = |line, text: &str| {
            let normalized = normalize(text);
            let mut cost = 0;
            for (position, word) in words.iter().enumerate() {
                let last = position + 1 == words.len();
                let Some(best) = normalized
                    .split_whitespace()
                    .filter_map(|known| fit(word, known, last, false))
                    .min()
                else {
                    return;
                };
                cost += best;
            }
            let typo = cost >= TYPO;
            if strict && typo {
                return;
            }
            if !typo && words.len() > 1 && terms(&normalized).join(" ").contains(&phrase) {
                cost -= 2;
            }
            // Title and credit hits retain precedence over lyric text in the combined top answer.
            let source = Arc::as_ptr(lyrics) as usize;
            hits.push((SearchHit::Lyrics { row, line, source }, cost + 6, typo));
        };
        match &**lyrics {
            Lyrics::Synced(lines) => {
                for (line, entry) in lines.iter().enumerate() {
                    add(line, &entry.text);
                }
            }
            Lyrics::Plain(text) => {
                for (line, entry) in text.lines().enumerate() {
                    add(line, entry);
                }
            }
            _ => {}
        }
    }
    hits
}

fn slack(n: usize, loose: bool) -> usize {
    if n > 7 || loose && n > 5 {
        2
    } else {
        usize::from(n > 3 || loose && n > 2)
    }
}

fn fit(q: &str, word: &str, last: bool, loose: bool) -> Option<i32> {
    let joined = word.starts_with('+');
    let w = word.strip_prefix('+').unwrap_or(word);
    let length = q.chars().count();
    if q == w {
        return Some(i32::from(last && length < 4));
    }
    if w.starts_with(q) {
        return (!joined || length >= 6).then_some(1);
    }
    if !joined && length > 2 && w.contains(q) {
        return Some(3);
    }
    let limit = slack(length, loose);
    if limit == 0
        || length < 4 && (w.chars().count() != length + 1 || w.chars().next() != q.chars().next())
    {
        return None;
    }
    let exact = edit_distance(q, w, limit, false);
    let leading = (exact.is_none() && last && length > 4)
        .then(|| edit_distance(q, w, limit, true))
        .flatten();
    let distance = exact.or(leading)?;
    if loose && length < 8 && distance > 1 && w.chars().next() != q.chars().next() {
        return None;
    }
    Some(TYPO + (distance.saturating_sub(1) as i32) * 6 + i32::from(leading.is_some()) * 2)
}

// Query text is bounded by the browse request. Stop as soon as the best row exceeds the edit limit.
fn edit_distance(a: &str, b: &str, limit: usize, open: bool) -> Option<usize> {
    let count = a.chars().count();
    let width = b.chars().count();
    if !open && count.abs_diff(width) > limit {
        return None;
    }
    // Long exact words already matched before this fallback.
    if count > 192 {
        return None;
    }
    let width = width.min(count + limit);
    let mut right = ['\0'; 195];
    for (out, c) in right.iter_mut().zip(b.chars().take(width)) {
        *out = c;
    }
    let [mut older, mut previous, mut next] = [[0; 196]; 3];
    for (index, value) in previous[..=width].iter_mut().enumerate() {
        *value = index;
    }
    let mut left = '\0';
    for (i, c) in a.chars().enumerate() {
        next[0] = i + 1;
        let mut low = next[0];
        for j in 0..width {
            let mut distance = (previous[j + 1] + 1)
                .min(next[j] + 1)
                .min(previous[j] + usize::from(c != right[j]));
            if i > 0 && j > 0 && left == right[j] && c == right[j - 1] {
                distance = distance.min(older[j - 1] + 1);
            }
            next[j + 1] = distance;
            low = low.min(distance);
        }
        if low > limit {
            return None;
        }
        std::mem::swap(&mut older, &mut previous);
        std::mem::swap(&mut previous, &mut next);
        left = c;
    }
    let distance = if open {
        *previous[..=width].iter().min()?
    } else {
        previous[width]
    };
    (distance <= limit).then_some(distance)
}

#[derive(Default)]
struct Filters<'a> {
    offline: bool,
    cloud: bool,
    unplayed: bool,
    favorite: bool,
    lyrics: bool,
    remix: bool,
    formats: Vec<&'a str>,
    year: Option<(String, bool)>,
    by: Option<String>,
    remixer: Option<String>,
    genre: Option<String>,
}

fn query(raw: &str) -> (String, Filters<'_>, String) {
    let mut filters = Filters::default();
    let mut text = String::new();
    for (word, _) in crate::browse::query_tokens(raw) {
        let lower = word.to_ascii_lowercase();
        match lower.as_str() {
            "offline" => filters.offline = true,
            "cloud" => filters.cloud = true,
            "unplayed" => filters.unplayed = true,
            "fav" | "favorites" => filters.favorite = true,
            "is:lyrics" => filters.lyrics = true,
            "is:remix" => filters.remix = true,
            "flac" | "mp3" | "m4a" | "wav" | "aiff" => filters.formats.push(word),
            _ => {
                if let Some(value) = lower.strip_prefix("by:") {
                    filters.by = Some(normalize(value.trim_matches('"')));
                } else if let Some(value) = lower.strip_prefix("remix:") {
                    filters.remixer = Some(normalize(value.trim_matches('"')));
                } else if let Some(value) = lower.strip_prefix("genre:") {
                    filters.genre = Some(normalize(value.trim_matches('"')));
                } else if let Some(value) = word
                    .strip_prefix("year:")
                    .or_else(|| word.ends_with("0s").then_some(word))
                {
                    let decade = value.ends_with('s');
                    let year = value.trim_end_matches('s');
                    if !year.is_empty()
                        && year.len() <= 4
                        && year.bytes().all(|b| b.is_ascii_digit())
                    {
                        let year = if decade && year.len() == 2 {
                            format!(
                                "{}{year}",
                                if year.as_bytes()[0] > b'2' {
                                    "19"
                                } else {
                                    "20"
                                }
                            )
                        } else {
                            year.to_owned()
                        };
                        filters.year = Some((year, decade));
                    } else {
                        text.push_str(word);
                        text.push(' ');
                    }
                } else {
                    text.push_str(word);
                    text.push(' ');
                }
            }
        }
    }
    let typed = text.trim_end().to_owned();
    let mut text = normalize(&text);
    for phrase in ["remix by ", "remixes by ", "remixed by "] {
        if let Some((at, _)) = text
            .match_indices(phrase)
            .find(|(at, _)| *at == 0 || text.as_bytes()[*at - 1] == b' ')
        {
            filters.remixer = Some(text[at + phrase.len()..].to_owned());
            text.truncate(at);
            break;
        }
    }
    (text, filters, typed)
}

fn name_marks(title: &str, terms: &[&str], typo: bool) -> Box<[pxui::TextSpan]> {
    if terms.is_empty() {
        return Box::new([]);
    }
    let mut spans = Vec::new();
    let mut cursor = 0;
    for word in title.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '’' | '$' | '¥'))
    {
        let start = cursor;
        cursor += word.len();
        if cursor < title.len() {
            cursor += title[cursor..].chars().next().unwrap().len_utf8();
        }
        if word.is_empty() {
            continue;
        }
        let name = normalize(word);
        let mut length = 0;
        for (i, term) in terms.iter().enumerate() {
            let last = i + 1 == terms.len();
            if let Some(cost) = fit(term, &name, last, typo) {
                length = length.max(
                    if cost == 1
                        && !typo
                        && name.len() == word.len()
                        && name.starts_with(term)
                        && word.is_char_boundary(term.len())
                    {
                        term.len()
                    } else {
                        word.len()
                    },
                );
            }
        }
        if length > 0 {
            spans.push(pxui::TextSpan::new(start as u32, (start + length) as u32).weight(500));
        }
    }
    spans.into_boxed_slice()
}

impl Library {
    pub fn discovery_search(&self, raw: &str) -> DiscoverySearch {
        self.discovery_search_cancellable(raw, || false).unwrap()
    }

    /// Prepared on the catalog worker. A superseded query returns no result.
    pub fn discovery_search_cancellable(
        &self,
        raw: &str,
        cancelled: impl Fn() -> bool,
    ) -> Option<DiscoverySearch> {
        if cancelled() {
            return None;
        }
        let (text, filters, display_query) = query(raw);
        let words = terms(&text);
        let exact = whole(&words);
        let d = &self.discovery;
        let index = &d.search;
        let resolve_artists = |filter: Option<&str>| {
            filter.map(|filter| {
                let words = terms(filter);
                let exact = whole(&words);
                let mut hits = index.scan(&words, false, &d.credits, &cancelled);
                if hits.iter().any(|(_, _, typo)| !typo) {
                    hits.retain(|(_, _, typo)| !typo);
                }
                let mut ids = hits
                    .into_iter()
                    .filter_map(|(hit, _, _)| match hit {
                        SearchHit::Artist(i) => Some(i),
                        _ => None,
                    })
                    .collect::<std::collections::HashSet<_>>();
                if ids.iter().any(|i| index.artist_names[*i] == exact) {
                    ids.retain(|i| index.artist_names[*i] == exact);
                }
                ids
            })
        };
        if cancelled() {
            return None;
        }
        let mut artist_rank = vec![(0i64, 0usize); self.artists.len()];
        let mut release_plays = vec![0i64; self.albums.len()];
        for (row, credit) in d.credits.iter().enumerate() {
            let plays = d.play_counts[row];
            let release = &mut release_plays[d.track_to_release[row]];
            *release = release.saturating_add(plays);
            for &i in credit.artists.iter().chain(&credit.remixers) {
                let rank = &mut artist_rank[i];
                rank.0 = rank.0.saturating_add(plays);
                rank.1 += 1;
            }
        }
        let year = |row: usize| {
            self.row(row)
                .release_year
                .filter(|y| *y != 0)
                .or(d.releases[d.track_to_release[row]].year)
                .unwrap_or(0)
        };
        let by = resolve_artists(filters.by.as_deref());
        let remixers = resolve_artists(filters.remixer.as_deref());
        let allowed = |row: usize| {
            let song = self.row(row);
            let credit = &d.credits[row];
            let year = year(row);
            filters.genre.as_ref().is_none_or(|genre| {
                d.releases[d.track_to_release[row]]
                    .genres
                    .iter()
                    .any(|tag| tag.starts_with(genre))
            }) && (!filters.offline || d.on_device[row])
                && (!filters.cloud
                    || !d.on_device[row] && song.availability == Some(FileAvailability::InCloud))
                && (!filters.unplayed || d.play_counts[row] == 0)
                && (!filters.favorite || song.favorite)
                && (!filters.remix || !credit.remixers.is_empty())
                && (!filters.lyrics
                    || matches!(
                        d.lyrics.get(&song.id).map(Arc::as_ref),
                        Some(Lyrics::Plain(_) | Lyrics::Synced(_))
                    ))
                && filters
                    .formats
                    .iter()
                    .all(|f| f.eq_ignore_ascii_case(song.format))
                && filters.year.as_ref().is_none_or(|(filter, decade)| {
                    year > 0 && {
                        if *decade {
                            (year / 10 * 10).to_string() == *filter
                        } else {
                            year.to_string().starts_with(filter)
                        }
                    }
                })
                && by
                    .as_ref()
                    .is_none_or(|matching| credit.artists.iter().any(|i| matching.contains(i)))
                && remixers
                    .as_ref()
                    .is_none_or(|matching| credit.remixers.iter().any(|i| matching.contains(i)))
        };
        let nonempty = !raw.trim().is_empty();
        let filtered = filters.offline
            || filters.cloud
            || filters.unplayed
            || filters.favorite
            || filters.remix
            || filters.lyrics
            || !filters.formats.is_empty()
            || filters.year.is_some()
            || filters.by.is_some()
            || filters.remixer.is_some()
            || filters.genre.is_some();
        let permitted: Vec<_> = (0..self.len()).map(allowed).collect();
        let permits = |hit| match hit {
            SearchHit::Song(row) | SearchHit::Lyrics { row, .. } => permitted[row],
            SearchHit::Release(album) => {
                !filtered || self.albums[album].rows.iter().any(|row| permitted[*row])
            }
            SearchHit::Artist(artist) => {
                !filtered
                    || self.artists[artist].rows.iter().any(|row| {
                        permitted[*row]
                            && (d.credits[*row].artists.contains(&artist)
                                || d.credits[*row].remixers.contains(&artist))
                    })
            }
            SearchHit::List(_) => !filtered,
        };
        let mut hits = index.scan(&words, false, &d.credits, &cancelled);
        if cancelled() {
            return None;
        }
        let typed = words.join(" ");
        if typed.len() > 1 {
            for (hit, cost, typo) in &mut hits {
                if *typo {
                    continue;
                }
                match *hit {
                    SearchHit::Artist(i) if index.artist_names[i] == exact => *cost = -7,
                    SearchHit::Artist(i)
                        if (index.artist_names[i].starts_with(&typed)
                            || index.artist_names[i].starts_with(&exact))
                            && (artist_rank[i].0 > 0 || d.artists[i].top_songs.len() > 9) =>
                    {
                        *cost = -5
                    }
                    SearchHit::Release(i)
                        if index.release_heads[i] == exact && release_plays[i] > 0 =>
                    {
                        *cost = -6
                    }
                    SearchHit::Song(row)
                        if index.song_heads[row] == exact
                            && d.credits[row].remixers.is_empty()
                            && d.play_counts[row] > 0 =>
                    {
                        *cost = -6
                    }
                    _ => {}
                }
            }
        }
        let mut lyrics = lyric_hits(self, &permitted, &words, true, &cancelled);
        let mut typo = false;
        if !lyrics.is_empty() || hits.iter().any(|(_, _, typo)| !typo) {
            hits.retain(|(hit, cost, typo)| !typo || matches!(hit, SearchHit::Artist(i) if artist_rank[*i].0 > 0 && *cost < TYPO + 4));
        } else if !words.is_empty() {
            if hits.is_empty() {
                lyrics = lyric_hits(self, &permitted, &words, false, &cancelled);
                if lyrics.is_empty() {
                    hits = index.scan(&words, true, &d.credits, &cancelled);
                    if hits.is_empty() && words.len() == 1 {
                        hits = similar_names(index, words[0], &cancelled);
                    }
                }
            }
            typo = !hits.is_empty() || !lyrics.is_empty();
        }
        if cancelled() {
            return None;
        }
        hits.retain(|(hit, _, _)| permits(*hit));
        hits.append(&mut lyrics);
        if words.is_empty() && filtered && nonempty {
            hits.extend(
                (0..self.len())
                    .filter(|row| permitted[*row])
                    .map(|row| (SearchHit::Song(row), 0, false)),
            );
            for (album, group) in self.albums.iter().enumerate() {
                let count = group.rows.iter().filter(|row| permitted[**row]).count();
                if count > 1
                    || count > 0
                        && count == group.rows.len()
                        && !matches!(
                            d.releases[album].original_kind,
                            ReleaseKind::Single | ReleaseKind::Part
                        )
                {
                    hits.push((SearchHit::Release(album), 0, false));
                }
            }
        }
        let mut result = DiscoverySearch {
            typo,
            ..DiscoverySearch::default()
        };
        let artist = hits
            .iter()
            .filter_map(|(hit, cost, _)| match hit {
                SearchHit::Artist(i) => Some((*i, *cost)),
                _ => None,
            })
            .min_by_key(|(i, cost)| {
                (
                    *cost,
                    Reverse(artist_rank[*i].0),
                    Reverse(artist_rank[*i].1),
                    &index.artist_order[*i],
                    *i,
                )
            });
        result.artist_intent = artist.and_then(|(i, _)| {
            let name = &index.artist_names[i];
            let size = name.split_whitespace().count();
            (size <= words.len() && (name == &exact || result.typo && size == words.len()))
                .then_some(i)
        });
        if result.typo
            && result.artist_intent.is_none()
            && let Some(best) = hits
                .iter()
                .filter(|(hit, _, _)| !matches!(hit, SearchHit::Lyrics { .. }))
                .map(|(_, cost, _)| *cost)
                .min()
        {
            hits.retain(|(hit, cost, _)| {
                matches!(hit, SearchHit::Lyrics { .. }) || *cost <= best + 3
            });
        }
        let mut works = HashMap::<usize, (usize, i32)>::new();
        hits.retain_mut(|(hit, cost, _)| match *hit {
            SearchHit::Song(row) => {
                let credit = &d.credits[row];
                if let Some(i) = result.artist_intent {
                    if credit.remixers.contains(&i) {
                        *cost = -3;
                    } else if credit.artists.contains(&i) {
                        *cost = if credit.remixers.is_empty() { -3 } else { -2 };
                    }
                } else if !words.contains(&"remix") && !credit.remixers.is_empty() {
                    *cost += i32::from(!credit.remixers.iter().any(|i| {
                        terms(&normalize(&self.artists[*i].title))
                            .iter()
                            .any(|word| words.contains(word))
                    }));
                }
                let original = d.versions[row][0];
                let entry = works.entry(original).or_insert((row, *cost));
                if *cost < entry.1
                    || *cost == entry.1
                        && (row == original
                            || entry.0 != original && self.row(row).id < self.row(entry.0).id)
                {
                    *entry = (row, *cost);
                }
                false
            }
            SearchHit::Release(album) => {
                if result
                    .artist_intent
                    .is_some_and(|i| d.releases[album].artists.contains(&i))
                {
                    *cost = -3;
                }
                true
            }
            _ => true,
        });
        hits.extend(
            works
                .into_values()
                .map(|(row, cost)| (SearchHit::Song(row), cost, false)),
        );
        for (index, group) in self.collections.iter().enumerate() {
            if !filtered
                && text.len() >= 2
                && words.iter().all(|q| {
                    normalize(&group.title)
                        .split_whitespace()
                        .any(|w| w.starts_with(q))
                })
            {
                hits.push((SearchHit::List(Route::Collection(index)), 5, false));
            }
        }
        if cancelled() {
            return None;
        }
        hits.sort_by_cached_key(|(hit, cost, _)| {
            let (plays, size, key, kind, i) = match *hit {
                SearchHit::Artist(i) => (
                    artist_rank[i].0,
                    artist_rank[i].1 as i64,
                    index.artist_order[i].as_str(),
                    0,
                    i,
                ),
                SearchHit::Release(i) => (
                    release_plays[i],
                    self.albums[i].rows.len() as i64
                        + if matches!(
                            d.releases[i].original_kind,
                            ReleaseKind::Single | ReleaseKind::Part
                        ) {
                            0
                        } else {
                            10_000
                        },
                    index.release_order[i].0.as_str(),
                    1,
                    i,
                ),
                SearchHit::Song(i) => {
                    let song = self.row(i);
                    let order = if words.is_empty() {
                        // The prototype mixes filter-only results by a stable hash of the title.
                        let hash = song.title.chars().fold(2_166_136_261_u32, |hash, c| {
                            (hash ^ u32::from(c)).wrapping_mul(16_777_619)
                        });
                        i64::from(hash % 9973)
                    } else {
                        year(i).saturating_neg()
                    };
                    (d.play_counts[i], order, index.song_order[i].as_str(), 2, i)
                }
                SearchHit::Lyrics { row, .. } => (
                    d.play_counts[row],
                    0,
                    index.song_order[row].as_str(),
                    3,
                    row,
                ),
                SearchHit::List(Route::Collection(i)) => (
                    0,
                    self.collections[i].ids.len() as i64,
                    self.collections[i].title.as_str(),
                    4,
                    i,
                ),
                SearchHit::List(_) => unreachable!(),
            };
            let (credit, year, stable) = match *hit {
                SearchHit::Release(i) if words.is_empty() => (
                    "",
                    0,
                    self.albums[i]
                        .rows
                        .iter()
                        .filter(|row| permitted[**row])
                        .map(|row| self.row(*row).id)
                        .min()
                        .unwrap_or(i64::MAX),
                ),
                SearchHit::Release(i) => (
                    index.release_order[i].1.as_str(),
                    index.release_order[i].2,
                    i as i64,
                ),
                SearchHit::Song(row) | SearchHit::Lyrics { row, .. } => ("", 0, self.row(row).id),
                _ => ("", 0, i as i64),
            };
            (
                *cost,
                Reverse(plays),
                Reverse(size),
                key,
                kind,
                credit,
                year,
                stable,
            )
        });
        let mut top = None;
        let first =
            |accept: &dyn Fn(SearchHit) -> bool| hits.iter().find(|(hit, _, _)| accept(*hit));
        let song = first(
            &|hit| matches!(hit, SearchHit::Song(i) if result.artist_intent.is_none_or(|a| d.credits[i].artists.contains(&a))),
        );
        if !words.is_empty() {
            for candidate in [
                first(&|hit| matches!(hit, SearchHit::Artist(_))),
                first(&|hit| matches!(hit, SearchHit::Release(i) if result.artist_intent.is_none_or(|a| d.releases[i].artists.contains(&a)))),
                song,
                first(&|hit| matches!(hit, SearchHit::Lyrics { .. })),
                first(&|hit| matches!(hit, SearchHit::List(_))),
            ].into_iter().flatten() {
                let (hit, mut cost, _) = *candidate;
                let kind = match hit {
                    SearchHit::Artist(_) if result.artist_intent.is_some() => { cost = -9; 0 },
                    SearchHit::Artist(i) => {
                        if (index.artist_names[i].starts_with(&typed) || index.artist_names[i].starts_with(&exact))
                            && let Some((SearchHit::Song(row), song_cost, _)) = song
                            && index.song_names[*row] == exact
                        {
                            cost = cost.max(song_cost + 1);
                        }
                        0
                    }
                    SearchHit::Release(i) if matches!(d.releases[i].original_kind, ReleaseKind::Single | ReleaseKind::Part)
                        || d.releases[i].original_kind == ReleaseKind::Ep && self.albums[i].rows.iter().any(|row| index.song_names[*row] == index.release_names[i]) => {
                        if let Some((_, song_cost, _)) = song { cost = cost.max(*song_cost); }
                        3
                    }
                    SearchHit::Release(_) => 1,
                    SearchHit::Song(_) => 2,
                    SearchHit::Lyrics { .. } => 4,
                    SearchHit::List(_) => 5,
                };
                if top.is_none_or(|(rank, _)| (cost, kind) < rank) { top = Some(((cost, kind), hit)); }
            }
        }
        result.top = top.map(|(_, hit)| hit);
        for (hit, _, _) in hits {
            match hit {
                SearchHit::Artist(i) => result.artists.push(i),
                SearchHit::Release(i)
                    if result
                        .artist_intent
                        .is_some_and(|a| !d.releases[i].artists.contains(&a)) =>
                {
                    result.named_releases.push(i)
                }
                SearchHit::Release(i) => result.releases.push(i),
                SearchHit::Song(row) => {
                    let c = &d.credits[row];
                    if let Some(i) = result.artist_intent {
                        if c.artists.contains(&i) {
                            result.songs.push(row);
                        }
                        if c.remixers.contains(&i) {
                            result.remixes.push(row);
                        }
                        if !c.artists.contains(&i) && !c.remixers.contains(&i) {
                            result.other_songs.push(row);
                        }
                    } else {
                        result.songs.push(row);
                    }
                }
                SearchHit::Lyrics { row, source, .. } => {
                    result.lyrics.push(hit);
                    // Keep the address of the exact lyrics snapshot unique while these hits exist.
                    result
                        .lyric_sources
                        .entry(source)
                        .or_insert_with(|| d.lyrics[&self.row(row).id].clone());
                }
                SearchHit::List(route) => result.lists.push(route),
            }
        }
        let ids = |rows: &[usize]| {
            rows.iter()
                .filter(|row| !self.row(**row).blocked || d.on_device[**row])
                .map(|row| self.row(*row).id)
                .collect::<Arc<[i64]>>()
        };
        if let Some(artist) = result.artist_intent
            && result
                .songs
                .iter()
                .any(|&row| d.credits[row].artists.first() != Some(&artist))
        {
            result.songs_caption = format!("By and with {}", self.artists[artist].title);
        }
        if !result.named_releases.is_empty() || !result.other_songs.is_empty() {
            result.named_caption = format!("With “{display_query}” in a name");
        }
        for &row in result
            .songs
            .iter()
            .chain(&result.remixes)
            .chain(&result.other_songs)
        {
            let entry = self.row(row);
            let remixer = d.credits[row].remixers.iter().copied().find(|&artist| {
                result.artist_intent == Some(artist)
                    || index.artist_names[artist]
                        .split_whitespace()
                        .any(|word| words.contains(&word))
            });
            let why = remixer
                .filter(|&artist| !normalize(entry.title).contains(&index.artist_names[artist]));
            let versions = d.versions[row].len();
            if why.is_some() || versions > 1 {
                let mut detail = if let Some(artist) = why {
                    let credit = &d.credits[row];
                    let by = if credit.display_artist.is_empty() {
                        entry.artist
                    } else {
                        &credit.display_artist
                    };
                    format!("{by} · Remix by {}", self.artists[artist].title)
                } else {
                    entry.subtitle.to_owned()
                };
                if versions > 1 {
                    use std::fmt::Write;
                    let _ = write!(detail, " · {versions} versions");
                }
                result.song_detail.insert(row, detail);
            }
        }
        result.song_ids = ids(&result.songs);
        result.remix_ids = ids(&result.remixes);
        result.other_song_ids = ids(&result.other_songs);
        result.all_song_ids = ids(&unique(
            result
                .songs
                .iter()
                .chain(&result.remixes)
                .chain(&result.other_songs)
                .copied(),
        ));
        if typo && let Some(top) = result.top {
            let title = match top {
                SearchHit::Artist(index) => self.artists[index].title.as_str(),
                SearchHit::Release(index) => self.albums[index].title.as_str(),
                SearchHit::Song(row) => self.row(row).title,
                SearchHit::List(route) => self
                    .collection(route)
                    .map_or("", |list| list.title.as_str()),
                SearchHit::Lyrics { .. } => "",
            };
            let typed = raw.trim();
            if matches!(top, SearchHit::Lyrics { .. }) {
                result.top_caption = format!("Closest line to “{typed}”");
            } else if !title.is_empty() {
                let title = title.split(['[', '(']).next().unwrap_or(title).trim_end();
                result.top_caption = format!("Showing {title} for “{typed}”");
            }
        }
        if nonempty
            && result.top.is_none()
            && result.song_ids.is_empty()
            && result.releases.is_empty()
            && result.artists.is_empty()
            && result.remixes.is_empty()
            && result.other_songs.is_empty()
            && result.named_releases.is_empty()
            && result.lyrics.is_empty()
            && result.lists.is_empty()
        {
            let mut active = Vec::new();
            for (on, label) in [
                (filters.offline, "on this device"),
                (filters.unplayed, "not played yet"),
                (filters.lyrics, "with lyrics"),
                (filters.remix, "a remix"),
            ] {
                if on {
                    active.push(label.to_owned());
                }
            }
            active.extend(
                filters
                    .formats
                    .iter()
                    .map(|format| format.to_ascii_uppercase()),
            );
            if let Some(by) = filters.by {
                active.push(format!("by {by}"));
            }
            if let Some(remixer) = filters.remixer {
                active.push(format!("a remix by {remixer}"));
            }
            if let Some(genre) = filters.genre {
                active.push(format!("in {genre}"));
            }
            if let Some((year, decade)) = filters.year {
                active.push(if decade {
                    format!("from the {year}s")
                } else {
                    format!("from {year}")
                });
            }
            let typed = raw.trim();
            result.empty_facts = if active.is_empty() {
                format!("No name, title or lyric in your library has “{typed}”")
            } else {
                let mut facts = format!("No song in your library is {}", active.join(" and "));
                if !words.is_empty() {
                    facts.push_str(&format!(" and has “{typed}”"));
                }
                facts
            };
        }
        // shortcut: the ranked index precomputes the first six titles per kind, extend the projection when scoped pages need highlighting throughout.
        for hit in result
            .top
            .into_iter()
            .chain(
                result
                    .artists
                    .iter()
                    .take(6)
                    .copied()
                    .map(SearchHit::Artist),
            )
            .chain(
                result
                    .releases
                    .iter()
                    .chain(result.named_releases.iter())
                    .take(12)
                    .copied()
                    .map(SearchHit::Release),
            )
            .chain(
                [&result.songs, &result.remixes, &result.other_songs]
                    .into_iter()
                    .flat_map(|rows| rows.iter().take(6).copied().map(SearchHit::Song)),
            )
            .chain(result.lists.iter().take(3).copied().map(SearchHit::List))
        {
            let title = match hit {
                SearchHit::Artist(i) => self.artists[i].title.as_str(),
                SearchHit::Release(i) => self.albums[i].title.as_str(),
                SearchHit::Song(i) => self.row(i).title,
                SearchHit::List(route) => self
                    .collection(route)
                    .map_or("", |list| list.title.as_str()),
                SearchHit::Lyrics { .. } => "",
            };
            let spans = name_marks(title, &words, typo);
            if !spans.is_empty() {
                result.name_marks.insert(hit, spans);
            }
        }
        for group in crate::browse::FindGroup::ALL {
            let count = group.len(&result);
            let slot = group as usize;
            if count > 0 {
                result.group_counts[slot] = count.to_string();
            }
            if count > 5 {
                result.group_more[slot] = format!("Show all {count} {}", group.noun());
            }
        }
        (!cancelled()).then_some(result)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn review_long_valid_query_can_count_over_255_typo_hits() {
        let songs = ["Far", "Fbr", "Fbar"]
            .into_iter()
            .enumerate()
            .map(|(i, title)| lw_core::Song {
                id: Some(i as i64 + 1),
                title: title.into(),
                artist: "Example".into(),
                ..Default::default()
            })
            .collect();
        let library = super::Library::new(songs);
        let raw = "far fbr ".repeat(128);
        let query = crate::browse::Query::new(raw.trim_end()).unwrap();
        assert!(library.discovery_search(query.as_str()).songs.is_empty());
    }

    use super::*;
    use lw_core::Song;

    #[test]
    fn name_highlight_spans_preserve_utf8_and_stop_at_a_prefix() {
        let title = "Été / Soulwax";
        let spans = name_marks(title, &["ete", "soul"], false);
        let matched: Vec<_> = spans
            .iter()
            .map(|span| &title[span.start as usize..span.end as usize])
            .collect();
        assert_eq!(matched, ["Été", "Soul"]);
        assert_eq!(spans[1].weight, 500);
    }

    #[test]
    fn ranking_stops_after_a_newer_letter_and_restarts_with_its_query() {
        let library = Library::new(
            (1..=144)
                .map(|id| Song {
                    id: Some(id),
                    title: format!("Example Word{id}"),
                    ..Song::default()
                })
                .collect(),
        );
        let checks = std::cell::Cell::new(0);
        assert!(
            library
                .discovery_search_cancellable("e", || {
                    checks.set(checks.get() + 1);
                    checks.get() >= 4
                })
                .is_none()
        );
        let result = library.discovery_search("example word144");
        let songs = crate::browse::FindGroup::Songs as usize;
        assert_eq!(result.song_ids.first(), Some(&144));
        assert_eq!(result.group_counts[songs], "1");
        let many = library.discovery_search("example");
        assert_eq!(many.group_more[songs], "Show all 144 songs");
    }

    #[test]
    fn named_mix_matches_the_remixer_without_promoting_other_remixes_of_the_artist() {
        let song = |id, artist: &str, title: &str| Song {
            id: Some(id),
            title: title.into(),
            artist: artist.into(),
            ..Song::default()
        };
        let library = Library::new(vec![
            song(1, "Maker", "Track (Mixer Nite Version)"),
            song(2, "Mixer", "Track (Other Nite Version)"),
        ]);
        assert_eq!(
            library.discovery_search("mixer remix").song_ids.as_ref(),
            [1]
        );
    }

    #[test]
    fn remix_and_lyrics_are_search_words_unless_a_filter_is_explicit() {
        let song = |id, title: &str| Song {
            id: Some(id),
            title: title.into(),
            artist: "Example artist".into(),
            album: "Example release".into(),
            ..Song::default()
        };
        let library = Library::with_discovery(
            vec![
                song(1, "Remix"),
                song(2, "Dance (Guest Remix)"),
                song(3, "Lyrics"),
            ],
            &[],
            HashMap::new(),
            HashMap::from([(1, Arc::new(Lyrics::Plain("Some words".into())))]),
            None,
            |_| (0, None),
        );
        let remix = library.discovery_search("remix");
        assert_eq!(remix.song_ids.as_ref(), [1, 2]);
        let Some(SearchHit::Song(row)) = remix.top else {
            panic!("expected a top song");
        };
        assert_eq!(library.row(row).id, 1);
        assert!(remix.name_marks.contains_key(&remix.top.unwrap()));
        let filtered = library.discovery_search("is:remix");
        assert_eq!(filtered.song_ids.as_ref(), [2]);
        assert_eq!(filtered.top, None);
        assert_eq!(library.discovery_search("lyrics").song_ids.as_ref(), [3]);
        assert_eq!(library.discovery_search("is:lyrics").song_ids.as_ref(), [1]);
    }

    #[test]
    fn filter_only_search_uses_the_prototypes_title_order() {
        let songs = ["Alpha", "Beta", "Gamma"]
            .into_iter()
            .enumerate()
            .map(|(index, title)| Song {
                id: Some(index as i64 + 1),
                title: title.into(),
                file_extension: Some("flac".into()),
                ..Song::default()
            })
            .collect();
        let library = Library::new(songs);
        assert_eq!(
            library.discovery_search("flac").song_ids.as_ref(),
            [3, 1, 2]
        );
    }

    #[test]
    fn ranks_every_matching_lyric_line_and_uses_the_last_chance_name_match() {
        let song = Song {
            id: Some(5),
            title: "Abcdefghijklmnop".into(),
            artist: "Maker".into(),
            ..Song::default()
        };
        let lyrics = HashMap::from([(
            5,
            Arc::new(Lyrics::Plain("Stay awake\nQuiet room\nStill awake".into())),
        )]);
        let library =
            Library::with_discovery(vec![song], &[], HashMap::new(), lyrics, None, |_| (0, None));
        let source = Arc::as_ptr(&library.discovery.lyrics[&5]) as usize;
        assert_eq!(
            library.discovery_search("awake").lyrics,
            [
                SearchHit::Lyrics {
                    row: 0,
                    line: 0,
                    source
                },
                SearchHit::Lyrics {
                    row: 0,
                    line: 2,
                    source
                }
            ]
        );
        let fuzzy = library.discovery_search("abcxefghijklmnyq");
        assert!(fuzzy.typo);
        assert_eq!(fuzzy.top, Some(SearchHit::Song(0)));
    }

    #[test]
    fn searches_ten_thousand_tracks_with_artist_and_release_precedence() {
        let song = |id, title: &str, artist: &str, album: &str, track, here| Song {
            id: Some(id),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            track_number: Some(track),
            duration: Some(42.0),
            source_availability: Some(here),
            ..Song::default()
        };
        let mut songs = vec![
            song(
                1,
                "Vesperbell",
                "Named Artist",
                "First Album",
                1,
                FileAvailability::OnDevice,
            ),
            song(
                2,
                "Distant",
                "Vesperbell & Copper Cartographers",
                "Other",
                4,
                FileAvailability::InCloud,
            ),
            song(
                3,
                "Signal Garden II (Velvet Comet Nite Version)",
                "Named Artist",
                "First Album",
                5,
                FileAvailability::InCloud,
            ),
            song(
                4,
                "Café Echo",
                "Named Artist",
                "First Album",
                6,
                FileAvailability::OnDevice,
            ),
            song(
                5,
                "Vesperbell (Radio Edit)",
                "Named Artist",
                "Other Release",
                1,
                FileAvailability::InCloud,
            ),
        ];
        songs.extend((6..=10_000).map(|id| {
            song(
                id,
                &format!("Fixture Track {id}"),
                "Fictional Artist",
                "Fixture Shelf",
                id % 12 + 1,
                FileAvailability::InCloud,
            )
        }));
        let library = Library::new(songs);
        assert_eq!(
            library.discovery_search("vesperbell").top,
            Some(SearchHit::Song(0))
        );
        assert_eq!(
            library
                .discovery_search("velvet comet remix")
                .song_ids
                .as_ref(),
            [3]
        );
        assert_eq!(library.discovery_search("echo cafe").song_ids.as_ref(), [4]);
        let named = library.discovery_search("Vesperbell");
        assert!(named.song_detail[&0].ends_with(" · 2 versions"));
        let remixer = library.discovery_search("Velvet Comet");
        assert!(
            !remixer
                .song_detail
                .get(&2)
                .is_some_and(|detail| detail.contains("Remix by"))
        );
        assert!(
            library.discovery.artists[library.discovery.credits[0].artists[0]]
                .search_lead_facts
                .starts_with("Artist · ")
        );
        assert_eq!(
            library.discovery_search("cafe offline").song_ids.as_ref(),
            [4]
        );
        assert_eq!(
            library.discovery_search("vesperblel").song_ids.as_ref(),
            [1]
        );
        assert_eq!(library.discovery.versions[0].as_ref(), [0, 4]);
        let album = library.discovery.track_to_release[0];
        assert_eq!(library.discovery.releases[album].kind, ReleaseKind::Part);
        assert_eq!(
            library.discovery.releases[album].on_device_label,
            "2 of 3 on device"
        );
        assert_eq!(
            library.discovery.releases[album].on_device_ids.as_ref(),
            [1, 4]
        );
        let artist = library.discovery.credits[0].artists[0];
        let offline = library.discovery.artists[artist]
            .on_device_view
            .as_ref()
            .unwrap();
        assert!(offline.playable_ids.iter().all(|id| [1, 4].contains(id)));
        assert_eq!(offline.playable_ids.len(), 2);
    }
}
