use lyten_source::Origin;

/// Песня из чужой медиатеки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub duration_seconds: Option<u32>,
    pub artwork_url: Option<String>,
    /// Запись, которую плеер умеет играть сразу. `None`: песню надо искать.
    pub origin: Option<Origin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    Likes,
    Playlist,
}

/// То, что видно до переноса: по этому человек ставит галочки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionInfo {
    /// Устойчивый внутри сервиса, по нему повторный перенос узнаёт тот же плейлист.
    pub id: String,
    pub kind: CollectionKind,
    pub title: String,
    pub artwork_url: Option<String>,
    pub song_count: Option<u32>,
    /// `false`: сохранённый чужой плейлист, до выбора человека не переносим.
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub info: CollectionInfo,
    /// Порядок как в сервисе.
    pub songs: Vec<Song>,
    /// Сервис отдал не всё. Об этом говорим человеку.
    pub truncated: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("нет связи с сервисом")]
    Network(reqwest::Error),
    #[error("сервис отклонил запрос, код {}", .0.as_u16())]
    Rejected(reqwest::StatusCode),
    #[error("такого профиля или плейлиста нет")]
    Missing,
    #[error("медиатека закрыта: открой её в настройках сервиса")]
    Private,
    #[error("сервис не работает в этой стране")]
    Region,
    #[error("ответ незнакомой структуры")]
    Format,
}

impl From<reqwest::Error> for TransferError {
    /// В адресах бывают логины, в тексте ошибки им не место.
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }
}
