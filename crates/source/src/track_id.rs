//! Идентификатор трека несёт источник: `sc-123`, `sp-<base62>`, а ролик YouTube — без приставки.
//! Так лайки, сохранённые до появления других источников, остаются верными.

use std::{fmt, str::FromStr};

use crate::{Source, is_video_id};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TrackId {
    Youtube(String),
    Soundcloud(u64),
    /// 22 символа base62.
    Spotify(String),
}

#[derive(Debug, thiserror::Error)]
#[error("неверный идентификатор трека")]
pub struct InvalidTrackId;

impl TrackId {
    pub fn source(&self) -> Source {
        match self {
            Self::Youtube(_) => Source::Youtube,
            Self::Soundcloud(_) => Source::Soundcloud,
            Self::Spotify(_) => Source::Spotify,
        }
    }
}

impl FromStr for TrackId {
    type Err = InvalidTrackId;

    fn from_str(id: &str) -> Result<Self, InvalidTrackId> {
        if let Some(number) = id.strip_prefix("sc-")
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
        {
            return number
                .parse()
                .map(Self::Soundcloud)
                .map_err(|_| InvalidTrackId);
        }
        if let Some(base62) = id.strip_prefix("sp-")
            && base62.len() == 22
            && base62.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Ok(Self::Spotify(base62.into()));
        }
        if is_video_id(id) {
            return Ok(Self::Youtube(id.into()));
        }
        Err(InvalidTrackId)
    }
}

impl fmt::Display for TrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Youtube(id) => f.write_str(id),
            Self::Soundcloud(id) => write!(f, "sc-{id}"),
            Self::Spotify(id) => write!(f, "sp-{id}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_source_and_rejects_junk() {
        for id in ["dqK-S9e9720", "sc-2059349468", "sp-4uLU6hMCjMI75M1A2tKUQC"] {
            assert_eq!(id.parse::<TrackId>().unwrap().to_string(), id);
        }
        // Одиннадцать символов с приставкой источника, но не число — это ролик.
        assert!(matches!("sc-abcdefgh".parse(), Ok(TrackId::Youtube(_))));
        for id in [
            "",
            "sc-",
            "sp-short",
            "../../etc/pw",
            "sc-99999999999999999999999",
        ] {
            assert!(id.parse::<TrackId>().is_err(), "{id}");
        }
    }
}
