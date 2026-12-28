//! Откуда песня: площадка, номер записи на ней и чтение ответов сети со счётчиком байтов.
//! Открытый крейт: закрытый код сюда не подключать. Состав открытого — в `deploy/public.sh`.

mod track_id;
pub mod wire;

use serde::{Deserialize, Serialize};

pub use track_id::{InvalidTrackId, TrackId};

/// Откуда трек. Слушатель источников не видит: их выбирает `unify`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../../apps/client/src/api/generated/")
)]
pub enum Source {
    #[default]
    Youtube,
    Soundcloud,
    Spotify,
}

/// Место, где лежит запись.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../../apps/client/src/api/generated/")
)]
pub struct Origin {
    /// Текстовая форма `TrackId`.
    pub id: String,
    pub source: Source,
}

/// Идентификатор ролика уходит в URL и аргументы `yt-dlp`, поэтому формат строгий.
pub fn is_video_id(id: &str) -> bool {
    id.len() == 11 && is_safe_id(id)
}

/// Только знаки, из которых YouTube складывает идентификаторы.
pub fn is_safe_id(id: &str) -> bool {
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
