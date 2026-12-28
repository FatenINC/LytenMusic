//! Любимые и плейлисты Яндекс Музыки по логину или ссылке, без входа.
//! Из дата-центров сервис отвечает 451, поэтому работает только на устройстве человека.
//! Логины и адреса запросов в ошибки и логи не попадают.

mod address;
mod response;

use std::time::Duration;

use lyten_source::wire;
use reqwest::{RequestBuilder, header::CONTENT_TYPE};

use crate::{Collection, CollectionInfo, TransferError};
pub use address::{Address, PlaylistAddress, parse_address};
use response::Likes;
pub use response::parse_result;

const API: &str = "https://api.music.yandex.net";
/// Тысячу сервис тоже принимает, запас на случай ужесточения.
const TRACKS_PER_REQUEST: usize = 250;

pub struct Yandex {
    http: reqwest::Client,
}

impl Yandex {
    pub fn new() -> Result<Self, TransferError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self { http })
    }

    /// Что можно перенести из профиля: «Любимые» первыми, затем открытые плейлисты.
    /// `login` — из [`Address::Profile`].
    pub async fn list_collections(
        &self,
        login: &str,
    ) -> Result<Vec<CollectionInfo>, TransferError> {
        let likes = self.likes(login).await?;
        let url = format!("{API}/users/{login}/playlists/list");
        let playlists = response::parse_playlist_list(&self.fetch(self.http.get(url)).await?)?;
        match likes {
            Likes::Open(library) => {
                let mut collections = vec![library.info()];
                collections.extend(playlists);
                Ok(collections)
            }
            Likes::Closed if playlists.is_empty() => Err(TransferError::Private),
            Likes::Closed => Ok(playlists),
        }
    }

    /// Содержимое коллекции по [`CollectionInfo::id`] из [`Self::list_collections`].
    pub async fn read_collection(&self, id: &str) -> Result<Collection, TransferError> {
        match address::parse_collection_id(id).ok_or(TransferError::Missing)? {
            address::CollectionId::Likes { owner } => self.read_likes(&owner).await,
            address::CollectionId::Playlist(playlist) => self.read_playlist(&playlist).await,
        }
    }

    /// Отдельный плейлист по ссылке, адрес из [`Address::Playlist`].
    pub async fn read_playlist(
        &self,
        playlist: &PlaylistAddress,
    ) -> Result<Collection, TransferError> {
        let url = match playlist {
            PlaylistAddress::Numbered { owner, kind } => {
                format!("{API}/users/{owner}/playlists/{kind}")
            }
            PlaylistAddress::Uuid(uuid) => format!("{API}/playlist/{uuid}"),
        };
        response::parse_playlist(&self.fetch(self.http.get(url)).await?)
    }

    /// Ответ каталога по пути вроде `/search`. Содержимое достаёт [`parse_result`].
    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, TransferError> {
        self.fetch(self.http.get(format!("{API}{path}")).query(query))
            .await
    }

    async fn read_likes(&self, owner: &str) -> Result<Collection, TransferError> {
        let Likes::Open(library) = self.likes(owner).await? else {
            return Err(TransferError::Private);
        };
        let mut songs = Vec::with_capacity(library.tracks.len());
        for batch in library.track_ids().chunks(TRACKS_PER_REQUEST) {
            let request = self
                .http
                .post(format!("{API}/tracks"))
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(format!("track-ids={}", batch.join(",")));
            songs.extend(response::parse_tracks(&self.fetch(request).await?)?);
        }
        Ok(Collection {
            info: library.info(),
            truncated: songs.len() < library.tracks.len(),
            songs,
        })
    }

    async fn likes(&self, owner: &str) -> Result<Likes, TransferError> {
        let url = format!("{API}/users/{owner}/likes/tracks");
        response::parse_likes(&self.fetch(self.http.get(url)).await?)
    }

    async fn fetch(&self, request: RequestBuilder) -> Result<Vec<u8>, TransferError> {
        let response = wire::packed(request).send().await?;
        let status = response.status();
        let body = wire::body(response).await?;
        if status.is_success() {
            Ok(body)
        } else {
            Err(response::explain_rejection(status, &body))
        }
    }
}
