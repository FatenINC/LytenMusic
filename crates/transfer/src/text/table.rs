//! CSV с заголовком: сами находим разделитель, строку заголовка и нужные столбцы.

use super::{origin_from_link, parse_clock, video_origin};
use crate::Song;

const DELIMITERS: [char; 3] = [',', ';', '\t'];
/// В старых выгрузках Takeout перед песнями идёт блок о самом плейлисте.
const HEADER_SEARCH_ROWS: usize = 10;

const TITLES: [&str; 12] = [
    "trackname",
    "songtitle",
    "songname",
    "tracktitle",
    "title",
    "track",
    "song",
    "name", //
    "название",
    "песня",
    "трек",
    "композиция",
];
const TITLES_LONG_RU: [&str; 3] = ["названиетрека", "названиепесни", "названиекомпозиции"];
const ARTISTS: [&str; 7] = [
    "artistnames",
    "artistname",
    "artist",
    "artists", //
    "исполнитель",
    "исполнители",
    "артист",
];
const VIDEO_IDS: [&str; 4] = ["videoid", "идентификаторвидео", "идвидео", "idвидео"];
const LINKS: [&str; 7] = [
    "trackuri",
    "spotifyuri",
    "songurl",
    "uri",
    "url",
    "link",
    "ссылка",
];
const SPOTIFY_IDS: [&str; 3] = ["spotifyid", "spotifytrackid", "trackid"];
const MILLISECONDS: [&str; 3] = ["trackdurationms", "durationms", "длительностьмс"];
const DURATIONS: [&str; 5] = [
    "duration",
    "trackduration",
    "length",
    "time",
    "длительность",
];
const ARTWORKS: [&str; 2] = ["albumimageurl", "artworkurl"];

/// Строка таблицы: песня и то, к какой коллекции она относится.
#[derive(Debug)]
pub(super) struct Row {
    pub(super) song: Song,
    pub(super) playlist: Option<String>,
    pub(super) favorite: bool,
}

#[derive(Default)]
struct Columns {
    title: Option<usize>,
    /// Takeout кладёт каждого исполнителя в свой столбец.
    artists: Vec<usize>,
    video_id: Option<usize>,
    link: Option<usize>,
    spotify_id: Option<usize>,
    milliseconds: Option<usize>,
    duration: Option<usize>,
    artwork: Option<usize>,
    playlist: Option<usize>,
    kind: Option<usize>,
}

/// `None`: заголовка с песнями нет, это не таблица.
pub(super) fn parse(text: &str) -> Option<Vec<Row>> {
    let text = text.trim_start_matches('\u{FEFF}');
    DELIMITERS.iter().find_map(|&delimiter| {
        let mut records = Records::new(text, delimiter);
        let columns = records
            .by_ref()
            .take(HEADER_SEARCH_ROWS)
            .find_map(|record| Columns::find(&record))?;
        Some(records.filter_map(|record| columns.read(&record)).collect())
    })
}

impl Columns {
    fn find(header: &[String]) -> Option<Self> {
        let names: Vec<String> = header.iter().map(|name| normalize(name)).collect();
        // Порядок в списках — порядок предпочтения.
        let find = |known: &[&str]| {
            let mut positions = known
                .iter()
                .filter_map(|known| names.iter().position(|name| name == known));
            positions.next()
        };
        let artists = match find(&ARTISTS) {
            Some(column) => vec![column],
            None => numbered_artists(&names),
        };
        let columns = Self {
            title: find(&TITLES_LONG_RU).or_else(|| find(&TITLES)),
            artists,
            video_id: find(&VIDEO_IDS),
            link: find(&LINKS),
            spotify_id: find(&SPOTIFY_IDS),
            milliseconds: find(&MILLISECONDS),
            duration: find(&DURATIONS),
            artwork: find(&ARTWORKS),
            playlist: find(&["playlistname", "плейлист"]),
            kind: find(&["type"]),
        };
        let named = columns.title.is_some() && !columns.artists.is_empty();
        (named || columns.video_id.is_some()).then_some(columns)
    }

    /// `None`: строка не о песне.
    fn read(&self, record: &[String]) -> Option<Row> {
        let cell = |column: Option<usize>| {
            let text = record.get(column?)?.trim();
            (!text.is_empty()).then_some(text)
        };
        let kind = cell(self.kind).map(str::to_lowercase);
        if matches!(kind.as_deref(), Some("artist" | "album")) {
            return None;
        }
        let title = cell(self.title).unwrap_or_default();
        let origin = cell(self.video_id)
            .and_then(video_origin)
            .or_else(|| cell(self.link).and_then(origin_from_link))
            .or_else(|| {
                let id = cell(self.spotify_id)?;
                origin_from_link(&format!("spotify:track:{id}")).or_else(|| origin_from_link(id))
            });
        if title.is_empty() && origin.is_none() {
            return None;
        }
        let artists: Vec<&str> = self
            .artists
            .iter()
            .filter_map(|&column| cell(Some(column)))
            .flat_map(|names| names.split(';'))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        let duration = cell(self.milliseconds)
            .and_then(|text| text.parse::<u32>().ok())
            .map(|milliseconds| milliseconds / 1000)
            .or_else(|| {
                let text = cell(self.duration)?;
                parse_clock(text).or_else(|| text.parse().ok())
            });
        Some(Row {
            song: Song {
                title: title.into(),
                artist: artists.join(", "),
                duration_seconds: duration.filter(|&seconds| seconds > 0),
                artwork_url: cell(self.artwork)
                    .filter(|url| url.starts_with("https://"))
                    .map(Into::into),
                origin,
            },
            playlist: cell(self.playlist).map(Into::into),
            favorite: kind.as_deref() == Some("favorite"),
        })
    }
}

/// «Artist Name 1», «Artist Name 2», …
fn numbered_artists(names: &[String]) -> Vec<usize> {
    let is_artist = |name: &String| {
        ["artistname", "имяисполнителя", "исполнитель"]
            .iter()
            .filter_map(|prefix| name.strip_prefix(prefix))
            .any(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let columns = names.iter().enumerate();
    columns
        .filter(|(_, name)| is_artist(name))
        .map(|(index, _)| index)
        .collect()
}

/// «Artist Name(s)» и «artist_names» — один столбец.
fn normalize(name: &str) -> String {
    name.chars()
        .filter(|symbol| symbol.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Записи CSV по RFC 4180: в кавычках допустимы разделители, переводы строк и `""`.
struct Records<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
    delimiter: char,
}

impl<'a> Records<'a> {
    fn new(text: &'a str, delimiter: char) -> Self {
        Self {
            rest: text.chars().peekable(),
            delimiter,
        }
    }

    /// Содержимое после открывающей кавычки. Незакрытая кавычка тянется до конца файла.
    fn read_quoted(&mut self, cell: &mut String) {
        while let Some(symbol) = self.rest.next() {
            if symbol != '"' {
                cell.push(symbol);
            } else if self.rest.next_if_eq(&'"').is_some() {
                cell.push('"');
            } else {
                return;
            }
        }
    }
}

impl Iterator for Records<'_> {
    type Item = Vec<String>;

    fn next(&mut self) -> Option<Self::Item> {
        self.rest.peek()?;
        let mut record = Vec::new();
        let mut cell = String::new();
        while let Some(symbol) = self.rest.next() {
            match symbol {
                '"' if cell.is_empty() => self.read_quoted(&mut cell),
                '\n' => break,
                '\r' if self.rest.peek() == Some(&'\n') => {}
                _ if symbol == self.delimiter => record.push(std::mem::take(&mut cell)),
                _ => cell.push(symbol),
            }
        }
        record.push(cell);
        Some(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(text: &str) -> Vec<Song> {
        let rows = parse(text).expect("заголовок узнан");
        rows.into_iter().map(|row| row.song).collect()
    }

    #[test]
    fn reads_exportify() {
        let found = songs(
            "\u{FEFF}\"Track URI\",\"Track Name\",\"Album Name\",\"Artist Name(s)\",\"Album Image URL\",\"Track Duration (ms)\"\r\n\
             \"spotify:track:0000000000000000000000\",\"Say \"\"Hi\"\", now\",\"LP\",\"First;Second\",\"https://i.example/1\",\"215999\"\r\n\
             \"spotify:local:a:b:c:1\",\"Local\",\"\",\"Third\",\"\",\"0\"\r\n",
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].title, "Say \"Hi\", now");
        assert_eq!(found[0].artist, "First, Second");
        assert_eq!(found[0].duration_seconds, Some(215));
        assert_eq!(found[0].artwork_url.as_deref(), Some("https://i.example/1"));
        let origin = found[0].origin.as_ref().unwrap();
        assert_eq!(origin.id, "sp-0000000000000000000000");
        assert_eq!((found[1].duration_seconds, &found[1].origin), (None, &None));
    }

    #[test]
    fn reads_takeout_playlists_with_ids_only() {
        let new =
            "Video ID,Playlist Video Creation Timestamp\nAAAAAAAAAA0,2024-01-01T00:00:00+00:00\n";
        let old = "Playlist ID,Channel ID,Time Created,Title,Visibility\nPL1,UC1,2020-01-01,Mix,Private\n\n\
                   Video ID,Time Added\nAAAAAAAAAA0,2020-01-01 00:00:00 UTC\n\n";
        let russian = "Идентификатор видео,Время добавления\nAAAAAAAAAA0,2024-01-01\n";
        for text in [new, old, russian] {
            let found = songs(text);
            assert_eq!(found.len(), 1, "{text}");
            assert_eq!(found[0].title, "");
            assert_eq!(found[0].origin.as_ref().unwrap().id, "AAAAAAAAAA0");
        }
    }

    #[test]
    fn reads_takeout_library() {
        let found = songs(
            "Video ID,Song Title,Album Title,Artist Name 1,Artist Name 2\nAAAAAAAAAA0,Song,LP,One,Two\n",
        );
        assert_eq!(found[0].title, "Song");
        assert_eq!(found[0].artist, "One, Two");
        assert!(found[0].origin.is_some());
    }

    #[test]
    fn reads_every_delimiter() {
        for text in [
            "Исполнитель,Название,Длительность\nКино,\"Да, нет\",3:45",
            "Исполнитель;Название;Длительность\nКино;Да, нет;225",
            "Исполнитель\tНазвание\tДлительность\nКино\tДа, нет\t3:45\n",
        ] {
            let found = songs(text);
            assert_eq!(found[0].artist, "Кино", "{text}");
            assert_eq!(found[0].title, "Да, нет");
            assert_eq!(found[0].duration_seconds, Some(225));
        }
    }

    #[test]
    fn plain_list_is_not_a_table() {
        assert!(parse("Кино - Песня\nArtist, Title - Song").is_none());
    }
}
