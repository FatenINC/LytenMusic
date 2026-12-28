//! Список «Исполнитель - Песня» построчно: разные тире, нумерация, время в конце, ссылки.

use super::{origin_from_link, parse_clock, song_by_origin};
use crate::Song;

const DASHES: [char; 5] = ['-', '–', '—', '−', '―'];
/// Без пробелов вокруг дефис — часть слова, а эти тире всё равно разделяют.
const LONG_DASHES: [char; 3] = ['–', '—', '―'];

pub(super) fn parse(text: &str) -> Vec<Song> {
    let lines: Vec<&str> = meaningful_lines(text).collect();
    let numbered = is_numbered_without_dots(&lines);
    lines
        .into_iter()
        .filter_map(|line| {
            let line = if numbered {
                line.trim_start_matches(|symbol: char| symbol.is_ascii_digit())
            } else {
                strip_marker(line)
            };
            parse_line(line.trim())
        })
        .collect()
}

/// Хотя бы в половине строк есть исполнитель и песня.
pub(super) fn looks_like_song_list(text: &str) -> bool {
    let (mut total, mut split) = (0, 0);
    for line in meaningful_lines(text) {
        total += 1;
        split += usize::from(split_artist(line).is_some());
    }
    total > 0 && split * 2 >= total
}

fn meaningful_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(|line| line.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}'))
        .filter(|line| !line.is_empty())
}

fn parse_line(line: &str) -> Option<Song> {
    if let Some(origin) = origin_from_link(line) {
        return Some(song_by_origin(origin));
    }
    let (line, duration_seconds) = strip_duration(line);
    let (artist, title) = split_artist(line).unwrap_or(("", line));
    if !title.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(Song {
        title: title.into(),
        artist: artist.into(),
        duration_seconds,
        artwork_url: None,
        origin: None,
    })
}

/// «1 Кино - Песня»: число без точки снимаем, только если это сквозной счёт,
/// иначе пострадает «50 Cent».
fn is_numbered_without_dots(lines: &[&str]) -> bool {
    lines.len() > 1
        && lines.iter().enumerate().all(|(index, line)| {
            line.strip_prefix(&(index + 1).to_string())
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
        })
}

/// Убирает «12. », «12) », «№12 » и значки списка.
fn strip_marker(line: &str) -> &str {
    let bullet = line.strip_prefix(['•', '*', '·', '-', '–', '—']);
    if let Some(rest) = bullet.filter(|rest| rest.starts_with(char::is_whitespace)) {
        return rest.trim_start();
    }
    let signed = line.strip_prefix('№').map(str::trim_start);
    let number = signed.unwrap_or(line);
    let rest = number.trim_start_matches(|symbol: char| symbol.is_ascii_digit());
    let digits = number.len() - rest.len();
    if !(1..=5).contains(&digits) {
        return line;
    }
    match rest.strip_prefix(['.', ')']) {
        // «7.62» — не номер строки.
        Some(rest) if !rest.starts_with(|symbol: char| symbol.is_ascii_digit()) => {
            rest.trim_start()
        }
        None if signed.is_some() => rest.trim_start(),
        _ => line,
    }
}

fn strip_duration(line: &str) -> (&str, Option<u32>) {
    let Some((head, tail)) = line.rsplit_once(char::is_whitespace) else {
        return (line, None);
    };
    let clock = tail.trim_matches(['(', ')', '[', ']']);
    let Some(seconds) = parse_clock(clock) else {
        return (line, None);
    };
    let head = head.trim_end();
    let Some(before_dash) = head.strip_suffix(DASHES) else {
        return (head, Some(seconds));
    };
    // «Исполнитель - 4:33»: время здесь и есть название.
    if split_artist(before_dash).is_some() {
        (before_dash.trim_end(), Some(seconds))
    } else {
        (line, None)
    }
}

/// Разделители по убыванию надёжности: табуляция, тире с пробелами,
/// длинное тире без пробелов, дефис с пробелом с одной стороны.
fn split_artist(line: &str) -> Option<(&str, &str)> {
    let dash_at = |accept: &dyn Fn(char, bool, bool) -> bool| {
        line.char_indices().find_map(|(index, symbol)| {
            if !DASHES.contains(&symbol) {
                return None;
            }
            let (left, right) = (&line[..index], &line[index + symbol.len_utf8()..]);
            let before = left.ends_with(char::is_whitespace);
            let after = right.starts_with(char::is_whitespace);
            let filled = !left.trim().is_empty() && !right.trim().is_empty();
            (filled && accept(symbol, before, after)).then_some((left, right))
        })
    };
    let (artist, title) = line
        .split_once('\t')
        .or_else(|| line.split_once(" -- "))
        .or_else(|| dash_at(&|_, before, after| before && after))
        .or_else(|| dash_at(&|symbol, _, _| LONG_DASHES.contains(&symbol)))
        .or_else(|| dash_at(&|_, before, after| before || after))?;
    let (artist, title) = (artist.trim(), title.trim());
    (!artist.is_empty() && !title.is_empty()).then_some((artist, title))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(String, String, Option<u32>)> {
        let songs = parse(text).into_iter();
        songs
            .map(|song| (song.artist, song.title, song.duration_seconds))
            .collect()
    }

    #[test]
    fn reads_every_way_to_write_a_song() {
        for (line, artist, title, duration) in [
            ("Кино - Песня", "Кино", "Песня", None),
            ("Кино – Песня", "Кино", "Песня", None),
            ("Кино — Песня - Live", "Кино", "Песня - Live", None),
            ("Кино—Песня", "Кино", "Песня", None),
            ("Кино- Песня", "Кино", "Песня", None),
            ("Кино -- Песня", "Кино", "Песня", None),
            ("Кино\tПесня\t3:45", "Кино", "Песня", Some(225)),
            ("Ne-Yo - So-So", "Ne-Yo", "So-So", None),
            ("12. Кино - Песня 3:45", "Кино", "Песня", Some(225)),
            ("3) Кино - Песня (1:02:03)", "Кино", "Песня", Some(3723)),
            ("№7 Кино - Песня [0:59]", "Кино", "Песня", Some(59)),
            ("• Кино - Песня - 3:45", "Кино", "Песня", Some(225)),
            ("John Cage - 4:33", "John Cage", "4:33", None),
            ("50 Cent - 21 Questions", "50 Cent", "21 Questions", None),
            ("7.62 - Песня", "7.62", "Песня", None),
            ("Просто Ne-Yo", "", "Просто Ne-Yo", None),
        ] {
            let expected = (artist.to_owned(), title.to_owned(), duration);
            assert_eq!(read(line), [expected], "{line}");
        }
    }

    #[test]
    fn skips_empty_lines_and_keeps_order() {
        let songs = read("\u{FEFF}\r\n A - 1\r\n\r\n---\r\n  \r\nB - 2\r\n");
        let titles: Vec<_> = songs.iter().map(|song| song.1.as_str()).collect();
        assert_eq!(titles, ["1", "2"]);
    }

    #[test]
    fn strips_bare_numbers_only_when_they_count_lines() {
        assert_eq!(read("1 A - X\n2 B - Y")[1].0, "B");
        assert_eq!(read("1 A - X\n50 Cent - Y")[1].0, "50 Cent");
    }

    #[test]
    fn keeps_links_playable() {
        let songs = parse("https://youtu.be/AAAAAAAAAA0\nA - B");
        assert_eq!(songs[0].origin.as_ref().unwrap().id, "AAAAAAAAAA0");
        assert!(songs[1].origin.is_none());
    }
}
