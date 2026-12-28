//! Публичный плейлист или песня Spotify по ссылке, без входа: разбор страницы встраиваемого плеера.
//! Страница отдаёт первые 100 песен (проверено 26.12.2026 на плейлисте из 10 000), продолжения у неё нет.
//! Полное число песен берём со страницы самого плейлиста, и только когда упёрлись в предел.

use std::time::Duration;

use lyten_source::{Origin, Source, TrackId};
use reqwest::{Client, StatusCode, header::USER_AGENT};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{Collection, CollectionInfo, CollectionKind, Song, TransferError};

const EMBED_LIMIT: usize = 100;
const TIMEOUT: Duration = Duration::from_secs(20);

/// Читает плейлист по ссылке или `spotify:playlist:…`. Закрытый плейлист Spotify не отличает от
/// несуществующего, оба дают `Missing`.
pub async fn playlist(http: &Client, link: &str) -> Result<Collection, TransferError> {
    let id = playlist_id(link).ok_or(TransferError::Missing)?;
    let page = page(
        http,
        &format!("https://open.spotify.com/embed/playlist/{id}"),
    )
    .await?;
    let entity: Entity = parse_embed(&page)?;
    let total = if entity.track_list.len() < EMBED_LIMIT {
        Some(entity.track_list.len())
    } else {
        full_count(http, id).await
    };
    Ok(collection(id, entity, total))
}

/// Название и исполнители песни по номеру: из приложения Spotify песни копируются голыми ссылками.
pub async fn track(http: &Client, id: &str) -> Result<Song, TransferError> {
    let page = page(http, &format!("https://open.spotify.com/embed/track/{id}")).await?;
    let entity: TrackEntity = parse_embed(&page)?;
    Ok(track_song(id, entity))
}

/// Идентификатор из ссылки на плейлист. `None`: это не плейлист Spotify.
#[must_use]
pub fn playlist_id(link: &str) -> Option<&str> {
    let link = link.trim();
    let path = match link.strip_prefix("spotify:") {
        Some(uri) => uri,
        None => {
            let address = link
                .strip_prefix("https://")
                .or(link.strip_prefix("http://"))
                .unwrap_or(link);
            address.strip_prefix("open.spotify.com/")?
        }
    };
    let path = path.split(['?', '#']).next()?;
    let mut parts = path.split(['/', ':']);
    parts.find(|part| *part == "playlist")?;
    let id = parts.next()?;
    (id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(id)
}

async fn page(http: &Client, url: &str) -> Result<String, TransferError> {
    let request = http.get(url).header(USER_AGENT, "Mozilla/5.0");
    let answer = request.timeout(TIMEOUT).send().await?;
    match answer.status() {
        status if status.is_success() => Ok(answer.text().await?),
        StatusCode::NOT_FOUND => Err(TransferError::Missing),
        status => Err(TransferError::Rejected(status)),
    }
}

/// Без этого числа перенос возможен, поэтому отказ только делает его неизвестным.
async fn full_count(http: &Client, id: &str) -> Option<usize> {
    let page = page(http, &format!("https://open.spotify.com/playlist/{id}")).await;
    parse_song_count(&page.ok()?)
}

fn parse_song_count(page: &str) -> Option<usize> {
    let (_, rest) = page.split_once(r#"name="music:song_count" content=""#)?;
    rest.split('"').next()?.parse().ok()
}

#[derive(Deserialize)]
struct NextData<E> {
    props: Props<E>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Props<E> {
    page_props: PageProps<E>,
}

/// Страница ошибки приходит с HTTP 200, настоящий код лежит в `status`.
#[derive(Deserialize)]
struct PageProps<E> {
    status: Option<u16>,
    state: Option<State<E>>,
}

#[derive(Deserialize)]
struct State<E> {
    data: Data<E>,
}

#[derive(Deserialize)]
struct Data<E> {
    entity: E,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackEntity {
    name: String,
    artists: Vec<Artist>,
    /// Миллисекунды.
    duration: u32,
    #[serde(default)]
    is_playable: bool,
}

#[derive(Deserialize)]
struct Artist {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entity {
    title: String,
    cover_art: Option<CoverArt>,
    track_list: Vec<Row>,
}

#[derive(Deserialize)]
struct CoverArt {
    sources: Vec<Cover>,
}

#[derive(Deserialize)]
struct Cover {
    url: String,
    width: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    uri: String,
    title: String,
    /// Артисты через запятую.
    subtitle: String,
    /// Миллисекунды.
    duration: u32,
    #[serde(default)]
    is_playable: bool,
}

fn parse_embed<E: DeserializeOwned>(page: &str) -> Result<E, TransferError> {
    let json = page
        .split_once(r#"id="__NEXT_DATA__""#)
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map(|(json, _)| json)
        .ok_or(TransferError::Format)?;
    let data: NextData<E> = serde_json::from_str(json).map_err(|_| TransferError::Format)?;
    let PageProps { status, state } = data.props.page_props;
    if let Some(state) = state {
        return Ok(state.data.entity);
    }
    let status = status.and_then(|code| StatusCode::from_u16(code).ok());
    Err(match status {
        Some(StatusCode::NOT_FOUND) => TransferError::Missing,
        Some(status) => TransferError::Rejected(status),
        None => TransferError::Format,
    })
}

/// `total` пуст, когда предел достигнут, а полное число узнать не удалось.
fn collection(id: &str, entity: Entity, total: Option<usize>) -> Collection {
    let truncated = total.is_none_or(|total| total > entity.track_list.len());
    let covers = entity.cover_art.map(|art| art.sources).unwrap_or_default();
    let cover = covers
        .iter()
        .find(|cover| cover.width == Some(300))
        .or(covers.first());
    let title = match entity.title.trim() {
        "" => "Без названия",
        title => title,
    };
    Collection {
        info: CollectionInfo {
            id: id.into(),
            kind: CollectionKind::Playlist,
            title: title.into(),
            artwork_url: cover.map(|cover| cover.url.clone()),
            song_count: total.and_then(|total| u32::try_from(total).ok()),
            own: true,
        },
        songs: entity.track_list.into_iter().filter_map(song).collect(),
        truncated,
    }
}

fn track_song(id: &str, entity: TrackEntity) -> Song {
    let artists: Vec<String> = entity
        .artists
        .into_iter()
        .map(|artist| artist.name)
        .collect();
    Song {
        title: entity.name,
        artist: artists.join(", "),
        duration_seconds: Some(entity.duration / 1000).filter(|seconds| *seconds > 0),
        artwork_url: None,
        origin: entity.is_playable.then(|| Origin {
            id: format!("sp-{id}"),
            source: Source::Spotify,
        }),
    }
}

/// Выпуски подкастов пропускаем: это не песни. Обложек отдельных песен на странице нет.
fn song(row: Row) -> Option<Song> {
    if row.title.is_empty() || row.uri.starts_with("spotify:episode:") {
        return None;
    }
    let id = row.uri.strip_prefix("spotify:track:");
    let id = id.and_then(|id| format!("sp-{id}").parse::<TrackId>().ok());
    Some(Song {
        title: row.title,
        // Между артистами Spotify ставит неразрывный пробел.
        artist: row.subtitle.replace('\u{a0}', " "),
        duration_seconds: Some(row.duration / 1000).filter(|seconds| *seconds > 0),
        artwork_url: None,
        origin: id.filter(|_| row.is_playable).map(|id| Origin {
            id: id.to_string(),
            source: Source::Spotify,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdefABCDEF";

    fn embed(props: &str) -> String {
        format!(
            r#"<html><script id="__NEXT_DATA__" type="application/json">{{"props":{{"pageProps":{props}}},"page":"/playlist/[id]"}}</script></html>"#
        )
    }

    #[test]
    fn recognizes_playlist_links() {
        for link in [
            format!("https://open.spotify.com/playlist/{ID}?si=abc"),
            format!(" open.spotify.com/intl-ru/playlist/{ID} "),
            format!("https://open.spotify.com/user/someone/playlist/{ID}#x"),
            format!("https://open.spotify.com/embed/playlist/{ID}"),
            format!("spotify:playlist:{ID}"),
            format!("spotify:user:someone:playlist:{ID}"),
        ] {
            assert_eq!(playlist_id(&link), Some(ID), "{link}");
        }
        for link in [
            format!("https://open.spotify.com/album/{ID}"),
            format!("https://example.com/playlist/{ID}"),
            "https://open.spotify.com/playlist/../../x".into(),
            "https://open.spotify.com/playlist/".into(),
        ] {
            assert_eq!(playlist_id(&link), None, "{link}");
        }
    }

    #[test]
    fn reads_songs_in_order() {
        let page = embed(&format!(
            r#"{{"state":{{"data":{{"entity":{{"title":"Дорога","coverArt":{{"sources":[
                {{"height":640,"width":640,"url":"https://i/640"}},{{"height":300,"width":300,"url":"https://i/300"}}]}},
              "trackList":[
                {{"uri":"spotify:track:{ID}","title":"Первая","subtitle":"Один,\u00a0Два","duration":225834,"isPlayable":true}},
                {{"uri":"spotify:episode:{ID}","title":"Подкаст","subtitle":"Шоу","duration":1000,"isPlayable":true}},
                {{"uri":"spotify:track:{ID}","title":"Закрытая","subtitle":"Три","duration":0,"isPlayable":false}}]}}}}}}}}"#
        ));
        let got = collection(ID, parse_embed::<Entity>(&page).unwrap(), Some(3));
        let song = |title: &str, artist: &str, duration_seconds, origin| Song {
            title: title.into(),
            artist: artist.into(),
            duration_seconds,
            artwork_url: None,
            origin,
        };
        let origin = Origin {
            id: format!("sp-{ID}"),
            source: Source::Spotify,
        };
        assert_eq!(
            got.songs,
            [
                song("Первая", "Один, Два", Some(225), Some(origin)),
                song("Закрытая", "Три", None, None)
            ]
        );
        assert_eq!(got.info.title, "Дорога");
        assert_eq!(got.info.artwork_url.as_deref(), Some("https://i/300"));
        assert!(!got.truncated);
    }

    #[test]
    fn tells_when_the_page_shows_only_a_part() {
        let entity = || Entity {
            title: String::new(),
            cover_art: None,
            track_list: (0..EMBED_LIMIT)
                .map(|_| Row {
                    uri: format!("spotify:track:{ID}"),
                    title: "Песня".into(),
                    subtitle: "Артист".into(),
                    duration: 1000,
                    is_playable: true,
                })
                .collect(),
        };
        let count = parse_song_count(r#"<meta name="music:song_count" content="10000"/>"#);
        assert_eq!(count, Some(10_000));
        let cut = collection(ID, entity(), count);
        assert!(cut.truncated);
        assert_eq!(cut.info.song_count, Some(10_000));
        assert!(!collection(ID, entity(), Some(100)).truncated);
        assert!(collection(ID, entity(), None).truncated);
    }

    #[test]
    fn reads_a_single_track() {
        let page = embed(
            r#"{"state":{"data":{"entity":{"type":"track","name":"Песня","artists":[{"name":"Один"},{"name":"Два"}],"duration":213560,"isPlayable":true}}}}"#,
        );
        let song = track_song(ID, parse_embed(&page).unwrap());
        assert_eq!(
            (song.title.as_str(), song.artist.as_str()),
            ("Песня", "Один, Два")
        );
        assert_eq!(song.duration_seconds, Some(213));
        assert_eq!(song.origin.unwrap().id, format!("sp-{ID}"));
    }

    #[test]
    fn error_page_is_not_a_format_change() {
        let missing = embed(r#"{"status":404,"title":"Page not found"}"#);
        assert!(matches!(
            parse_embed::<Entity>(&missing),
            Err(TransferError::Missing)
        ));
        assert!(matches!(
            parse_embed::<Entity>("<html></html>"),
            Err(TransferError::Format)
        ));
    }
}
