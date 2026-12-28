//! Песни из вставленного текста и файлов TXT/CSV. Без сети и диска.
//! Знает выгрузки Exportify, `TuneMyMusic` и Google Takeout, остальное читает построчно.
//! В Takeout бывает только номер ролика: тогда `title` и `artist` пустые, а `origin` заполнен.

mod encoding;
mod lines;
mod table;

use lyten_source::{Origin, Source, TrackId};

use crate::{Collection, CollectionInfo, CollectionKind, Song, TransferError};

/// Как сервисы и выгрузки называют любимые песни.
const LIKES_TITLES: [&str; 8] = [
    "liked",
    "liked songs",
    "liked music",
    "favorite songs",
    "любимые",
    "мне нравится",
    "понравившиеся",
    "музыка, которая мне понравилась",
];

/// Песни из поля вставки в исходном порядке. Строка без разделителя остаётся
/// в `title` целиком, `artist` тогда пустой: искать её всё равно можно.
#[must_use]
pub fn read_pasted(text: &str) -> Vec<Song> {
    match table::parse(text) {
        Some(rows) => rows.into_iter().map(|row| row.song).collect(),
        None => lines::parse(text),
    }
}

/// Коллекции из файла. Одна, если в файле нет столбца с плейлистом.
/// Повторный перенос узнаёт коллекцию по названию, другого признака в файлах нет.
///
/// # Errors
/// `Format`: песен в файле нет.
pub fn read_file(file_name: &str, bytes: &[u8]) -> Result<Vec<Collection>, TransferError> {
    let text = encoding::decode(bytes);
    let file_title = title_from_file_name(file_name);
    let Some(rows) = table::parse(&text) else {
        // CSV с незнакомыми столбцами: построчно вышел бы мусор вместо песен.
        if is_csv(file_name) && !lines::looks_like_song_list(&text) {
            return Err(TransferError::Format);
        }
        let songs = lines::parse(&text);
        if songs.is_empty() {
            return Err(TransferError::Format);
        }
        return Ok(vec![collection(file_title, false, songs)]);
    };

    let mut groups: Vec<(String, bool, Vec<Song>)> = Vec::new();
    for row in rows {
        let title = match row.playlist {
            Some(playlist) => playlist,
            None if row.favorite => "Любимые".into(),
            None => file_title.clone(),
        };
        let known = groups
            .iter_mut()
            .rfind(|(known, favorite, _)| *known == title && *favorite == row.favorite);
        match known {
            Some((_, _, songs)) => songs.push(row.song),
            None => groups.push((title, row.favorite, vec![row.song])),
        }
    }
    if groups.is_empty() {
        return Err(TransferError::Format);
    }
    let collections = groups
        .into_iter()
        .map(|(title, favorite, songs)| collection(title, favorite, songs));
    Ok(collections.collect())
}

fn collection(title: String, favorite: bool, songs: Vec<Song>) -> Collection {
    let likes = favorite || LIKES_TITLES.contains(&title.to_lowercase().as_str());
    Collection {
        info: CollectionInfo {
            id: if likes { "likes".into() } else { title.clone() },
            kind: if likes {
                CollectionKind::Likes
            } else {
                CollectionKind::Playlist
            },
            title,
            artwork_url: None,
            song_count: u32::try_from(songs.len()).ok(),
            own: true,
        },
        songs,
        truncated: false,
    }
}

fn is_csv(file_name: &str) -> bool {
    file_name.to_lowercase().ends_with(".csv")
}

/// Exportify ставит `_` вместо пробелов, Takeout дописывает «-videos» на языке аккаунта.
fn title_from_file_name(file_name: &str) -> String {
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let title = ["-videos", "-видео"]
        .iter()
        .find_map(|suffix| stem.strip_suffix(suffix))
        .unwrap_or(stem)
        .replace('_', " ");
    let title = title.trim();
    if title.is_empty() {
        "Список песен".into()
    } else {
        title.into()
    }
}

/// Песня по ссылке или URI из YouTube и Spotify: `spotify:track:…`, `youtu.be/…`.
fn origin_from_link(link: &str) -> Option<Origin> {
    let link = link.trim();
    if let Some(id) = link.strip_prefix("spotify:track:") {
        return origin(&format!("sp-{id}"));
    }
    let address = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))?;
    let address = address.strip_prefix("www.").unwrap_or(address);
    let (host, path) = address.split_once('/')?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    match host {
        "open.spotify.com" => {
            // Бывает с языком: /intl-de/track/…
            let (_, id) = path
                .rsplit_once('/')
                .filter(|(head, _)| *head == "track" || head.ends_with("/track"))?;
            origin(&format!("sp-{id}"))
        }
        "youtu.be" => video_origin(path),
        "youtube.com" | "music.youtube.com" | "m.youtube.com" if path == "watch" => {
            let id = query.split('&').find_map(|pair| pair.strip_prefix("v="))?;
            video_origin(id)
        }
        _ => None,
    }
}

fn video_origin(id: &str) -> Option<Origin> {
    origin(id).filter(|origin| origin.source == Source::Youtube)
}

fn origin(id: &str) -> Option<Origin> {
    let track: TrackId = id.parse().ok()?;
    Some(Origin {
        source: track.source(),
        id: id.into(),
    })
}

fn song_by_origin(origin: Origin) -> Song {
    Song {
        title: String::new(),
        artist: String::new(),
        duration_seconds: None,
        artwork_url: None,
        origin: Some(origin),
    }
}

/// `3:45` или `1:02:03`.
fn parse_clock(text: &str) -> Option<u32> {
    let parts: Vec<&str> = text.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut seconds = 0_u32;
    for (index, part) in parts.iter().enumerate() {
        let digits = part.bytes().all(|byte| byte.is_ascii_digit());
        let width = if index == 0 { 1..=2 } else { 2..=2 };
        if !digits || !width.contains(&part.len()) {
            return None;
        }
        let value: u32 = part.parse().ok()?;
        if index > 0 && value > 59 {
            return None;
        }
        seconds = seconds * 60 + value;
    }
    Some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_collections_from_files() {
        for (file, title) in [
            ("Night_Drive.csv", "Night Drive"),
            ("Takeout/YouTube Music/playlists/Дорога-видео.csv", "Дорога"),
            ("Mix-videos.csv", "Mix"),
            (".csv", "Список песен"),
        ] {
            assert_eq!(title_from_file_name(file), title);
        }
        let liked = read_file("Liked_Songs.csv", b"Track Name,Artist Name(s)\nA,B\n").unwrap();
        assert_eq!(liked[0].info.kind, CollectionKind::Likes);
    }

    #[test]
    fn splits_tunemymusic_by_playlist() {
        let csv = "Track name,Artist name,Album,Playlist name,Type,ISRC\n\
                   A,X,,Road,Playlist,\nB,Y,,,Favorite,\nC,Z,,Road,Playlist,\nSolo,,,,Artist,\n";
        let collections = read_file("My Library.csv", csv.as_bytes()).unwrap();
        let seen: Vec<_> = collections
            .iter()
            .map(|found| {
                (
                    found.info.title.as_str(),
                    found.info.kind,
                    found.songs.len(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("Road", CollectionKind::Playlist, 2),
                ("Любимые", CollectionKind::Likes, 1),
            ]
        );
    }

    #[test]
    fn refuses_files_without_songs() {
        let playlists = "Playlist ID,Time Created,Title\nPL1,2021-01-01T00:00:00+00:00,Road\n";
        for (name, body) in [
            ("playlists.csv", playlists),
            ("a.txt", " \n\n"),
            ("b.csv", ""),
        ] {
            let result = read_file(name, body.as_bytes());
            assert!(matches!(result, Err(TransferError::Format)), "{name}");
        }
    }

    #[test]
    fn recognises_links() {
        let id = |link| origin_from_link(link).map(|origin| origin.id);
        let spotify = Some("sp-0000000000000000000000".to_owned());
        assert_eq!(id("spotify:track:0000000000000000000000"), spotify);
        assert_eq!(
            id("https://open.spotify.com/intl-de/track/0000000000000000000000?si=x"),
            spotify
        );
        let video = Some("AAAAAAAAAA0".to_owned());
        assert_eq!(
            id("https://music.youtube.com/watch?list=x&v=AAAAAAAAAA0"),
            video
        );
        assert_eq!(id("https://youtu.be/AAAAAAAAAA0?t=1"), video);
        assert_eq!(
            id("https://open.spotify.com/album/0000000000000000000000"),
            None
        );
        assert_eq!(id("spotify:local:x"), None);
    }
}
