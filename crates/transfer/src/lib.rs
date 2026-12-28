//! Чтение чужих медиатек: что лежит в сервисе или файле, без поиска и сохранения.
//! НЕ делает: сопоставление с нашими источниками и запись в коллекцию, это работа сервера.

mod model;
pub mod spotify_public;
pub mod text;
pub mod yandex;

pub use model::{Collection, CollectionInfo, CollectionKind, Song, TransferError};
