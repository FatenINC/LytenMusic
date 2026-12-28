//! Разбор ответов Яндекс Музыки. Без сети.

use reqwest::StatusCode;
use serde::{Deserialize, de::DeserializeOwned};

use super::address::{LIKED_KIND, collection_id};
use crate::{Collection, CollectionInfo, CollectionKind, Song, TransferError};

const ARTWORK_SIZE: &str = "400x400";

#[derive(Deserialize)]
struct Envelope<T> {
    result: T,
}

/// Закрытая медиатека приходит с кодом 200 и строкой вместо списка.
#[derive(Deserialize)]
#[serde(untagged)]
enum LikesResult {
    Open { library: Library },
    Closed(String),
}

pub(super) enum Likes {
    Open(Library),
    Closed,
}

#[derive(Deserialize)]
pub(super) struct Library {
    uid: u64,
    pub(super) tracks: Vec<LikedTrack>,
}

#[derive(Deserialize)]
pub(super) struct LikedTrack {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Playlist {
    uid: u64,
    kind: u64,
    title: String,
    track_count: Option<u32>,
    cover: Option<Cover>,
    #[serde(default)]
    tracks: Vec<PlaylistEntry>,
}

/// `uri` у своей обложки, `itemsUri` у мозаики из альбомов.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cover {
    uri: Option<String>,
    #[serde(default)]
    items_uri: Vec<String>,
}

#[derive(Deserialize)]
struct PlaylistEntry {
    track: Option<Track>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    title: Option<String>,
    version: Option<String>,
    #[serde(default)]
    artists: Vec<Artist>,
    duration_ms: Option<u64>,
    cover_uri: Option<String>,
}

#[derive(Deserialize)]
struct Artist {
    name: String,
}

#[derive(Deserialize)]
struct Failure {
    error: FailureReason,
}

#[derive(Deserialize)]
struct FailureReason {
    name: String,
}

impl Library {
    pub(super) fn info(&self) -> CollectionInfo {
        CollectionInfo {
            id: collection_id(self.uid, LIKED_KIND),
            kind: CollectionKind::Likes,
            title: "Любимые".into(),
            artwork_url: None,
            song_count: u32::try_from(self.tracks.len()).ok(),
            own: true,
        }
    }

    pub(super) fn track_ids(&self) -> Vec<&str> {
        self.tracks.iter().map(|track| track.id.as_str()).collect()
    }
}

impl Playlist {
    fn info(&self) -> CollectionInfo {
        let artwork = self.cover.as_ref().and_then(|cover| {
            let uri = cover.uri.as_ref().or(cover.items_uri.first())?;
            artwork_url(uri)
        });
        CollectionInfo {
            id: collection_id(self.uid, self.kind),
            kind: if self.kind == LIKED_KIND {
                CollectionKind::Likes
            } else {
                CollectionKind::Playlist
            },
            title: self.title.clone(),
            artwork_url: artwork,
            song_count: self.track_count,
            own: true,
        }
    }
}

impl Track {
    /// `None`: запись удалена, названия больше нет.
    fn into_song(self) -> Option<Song> {
        let mut title = self.title.filter(|title| !title.is_empty())?;
        if let Some(version) = self.version.filter(|version| !version.is_empty()) {
            title = format!("{title} ({version})");
        }
        let artists: Vec<String> = self.artists.into_iter().map(|artist| artist.name).collect();
        Some(Song {
            title,
            artist: artists.join(", "),
            duration_seconds: self
                .duration_ms
                .and_then(|ms| u32::try_from(ms / 1000).ok())
                .filter(|&seconds| seconds > 0),
            artwork_url: self.cover_uri.as_deref().and_then(artwork_url),
            origin: None,
        })
    }
}

pub(super) fn parse_likes(body: &[u8]) -> Result<Likes, TransferError> {
    match parse_result(body)? {
        LikesResult::Open { library } => Ok(Likes::Open(library)),
        LikesResult::Closed(reason) if reason == "private-library" => Ok(Likes::Closed),
        LikesResult::Closed(_) => Err(TransferError::Format),
    }
}

pub(super) fn parse_playlist_list(body: &[u8]) -> Result<Vec<CollectionInfo>, TransferError> {
    let playlists: Vec<Playlist> = parse_result(body)?;
    // «Любимые» читаем отдельно, второй раз они не нужны.
    let own = playlists.iter().filter(|list| list.kind != LIKED_KIND);
    Ok(own.map(Playlist::info).collect())
}

pub(super) fn parse_playlist(body: &[u8]) -> Result<Collection, TransferError> {
    let playlist: Playlist = parse_result(body)?;
    let info = playlist.info();
    let received = playlist.tracks.len();
    let songs: Vec<Song> = playlist
        .tracks
        .into_iter()
        .filter_map(|entry| entry.track?.into_song())
        .collect();
    let expected = info.song_count.map_or(received, |count| count as usize);
    Ok(Collection {
        info,
        truncated: songs.len() < expected.max(received),
        songs,
    })
}

pub(super) fn parse_tracks(body: &[u8]) -> Result<Vec<Song>, TransferError> {
    let tracks: Vec<Track> = parse_result(body)?;
    Ok(tracks.into_iter().filter_map(Track::into_song).collect())
}

pub(super) fn explain_rejection(status: StatusCode, body: &[u8]) -> TransferError {
    match status {
        StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS => TransferError::Region,
        StatusCode::NOT_FOUND | StatusCode::GONE => TransferError::Missing,
        _ => match serde_json::from_slice::<Failure>(body) {
            // Логина нет или человек ни разу не открывал Музыку.
            Ok(failure) if failure.error.name.ends_with("BindingError") => TransferError::Missing,
            _ => TransferError::Rejected(status),
        },
    }
}

/// Содержимое поля `result`, в которое сервис заворачивает каждый ответ.
pub fn parse_result<T: DeserializeOwned>(body: &[u8]) -> Result<T, TransferError> {
    serde_json::from_slice::<Envelope<T>>(body)
        .map(|envelope| envelope.result)
        .map_err(|_| TransferError::Format)
}

/// Сервис отдаёт адрес без схемы и с `%%` вместо размера.
fn artwork_url(uri: &str) -> Option<String> {
    (!uri.is_empty()).then(|| format!("https://{}", uri.replace("%%", ARTWORK_SIZE)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_open_and_closed_likes() {
        let open = br#"{"result":{"library":{"uid":7,"revision":1,"tracks":[
            {"id":"11","albumId":"1"},{"id":"12"}]}}}"#;
        let Likes::Open(library) = parse_likes(open).unwrap() else {
            panic!("медиатека открыта");
        };
        assert_eq!(library.track_ids(), ["11", "12"]);
        assert_eq!(library.info().id, "7:likes");
        assert_eq!(library.info().song_count, Some(2));

        let closed = parse_likes(br#"{"result":"private-library"}"#);
        assert!(matches!(closed, Ok(Likes::Closed)));
        let unknown = parse_likes(br#"{"result":"something-new"}"#);
        assert!(matches!(unknown, Err(TransferError::Format)));
    }

    #[test]
    fn lists_playlists_with_every_kind_of_cover() {
        let body = r#"{"result":[
            {"uid":7,"kind":3,"title":"Мне нравится","trackCount":2},
            {"uid":7,"kind":1000,"title":"Дорога","trackCount":5,
             "cover":{"type":"pic","uri":"avatars.example/a/%%?1"}},
            {"uid":7,"kind":1001,"title":"Мозаика","trackCount":4,
             "cover":{"type":"mosaic","itemsUri":["avatars.example/b/%%","avatars.example/c/%%"]}},
            {"uid":7,"kind":1002,"title":"Пусто","trackCount":0,
             "cover":{"error":"cover doesn't exist"}}]}"#;
        let list = parse_playlist_list(body.as_bytes()).unwrap();
        let seen: Vec<_> = list
            .iter()
            .map(|info| (info.id.as_str(), info.artwork_url.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [
                ("7:1000", Some("https://avatars.example/a/400x400?1")),
                ("7:1001", Some("https://avatars.example/b/400x400")),
                ("7:1002", None),
            ]
        );
    }

    #[test]
    fn keeps_named_songs_and_admits_the_loss() {
        let body = r#"{"result":{"uid":7,"kind":1000,"title":"Дорога","trackCount":3,"tracks":[
            {"id":1,"track":{"title":"Утро","version":"Remix","durationMs":61500,
              "artists":[{"name":"Первый"},{"name":"Second"}],"coverUri":"avatars.example/a/%%"}},
            {"id":2,"track":{"id":"2","error":"not-found"}},
            {"id":3}]}}"#;
        let playlist = parse_playlist(body.as_bytes()).unwrap();
        assert!(playlist.truncated);
        assert_eq!(
            playlist.songs,
            [Song {
                title: "Утро (Remix)".into(),
                artist: "Первый, Second".into(),
                duration_seconds: Some(61),
                artwork_url: Some("https://avatars.example/a/400x400".into()),
                origin: None,
            }]
        );
    }

    #[test]
    fn explains_rejections() {
        let no_user = br#"{"error":{"name":"ownerOtherwiseUserBindingError","message":""}}"#;
        for (code, body, expected) in [
            (451, &b""[..], "Region"),
            (404, b"", "Missing"),
            (401, no_user, "Missing"),
            (403, no_user, "Missing"),
            (403, b"<html>", "Rejected(403)"),
        ] {
            let error = explain_rejection(StatusCode::from_u16(code).unwrap(), body);
            assert_eq!(format!("{error:?}"), expected);
        }
    }
}
