//! Что человек вставил в поле: логин, ссылка на профиль или на плейлист.
//! Всё, что отсюда выходит, безопасно подставлять в путь запроса.

/// Постоянный номер плейлиста «Мне нравится» у каждого пользователя.
pub(super) const LIKED_KIND: u64 = 3;
const LIKES_SUFFIX: &str = "likes";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// Логин или номер пользователя.
    Profile(String),
    Playlist(PlaylistAddress),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaylistAddress {
    Numbered {
        owner: String,
        kind: u64,
    },
    /// Новый вид ссылок, `/playlists/<uuid>`. Бывает с приставкой: `lk.`, `ed.`.
    Uuid(String),
}

pub(super) enum CollectionId {
    Likes { owner: String },
    Playlist(PlaylistAddress),
}

/// `None`: это не логин и не ссылка Яндекс Музыки на профиль или плейлист.
#[must_use]
pub fn parse_address(input: &str) -> Option<Address> {
    let input = input.trim();
    let without_scheme = input
        .strip_prefix("https://")
        .or_else(|| input.strip_prefix("http://"))
        .unwrap_or(input);
    if !without_scheme.contains('/') {
        return parse_login(without_scheme).map(Address::Profile);
    }
    let (host, path) = without_scheme.split_once('/')?;
    if !host.starts_with("music.yandex.") {
        return None;
    }
    // Ссылка для вставки на сайт бывает и такой: /iframe/#playlist/логин/номер.
    let path = path.strip_prefix("iframe/").unwrap_or(path);
    let path = path.trim_start_matches('#');
    let path = path.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        ["users", owner, "playlists", kind] | ["playlist", owner, kind] => {
            Some(Address::Playlist(PlaylistAddress::Numbered {
                owner: parse_login(owner)?,
                kind: kind.parse().ok()?,
            }))
        }
        ["playlists" | "playlist", uuid] if is_uuid(uuid) => {
            Some(Address::Playlist(PlaylistAddress::Uuid((*uuid).into())))
        }
        ["users", owner, ..] => parse_login(owner).map(Address::Profile),
        _ => None,
    }
}

/// Номер владельца не меняется при смене логина, `playlistUuid` у «Любимых» непостоянен.
pub(super) fn collection_id(owner: u64, kind: u64) -> String {
    if kind == LIKED_KIND {
        format!("{owner}:{LIKES_SUFFIX}")
    } else {
        format!("{owner}:{kind}")
    }
}

pub(super) fn parse_collection_id(id: &str) -> Option<CollectionId> {
    let (owner, kind) = id.split_once(':')?;
    let owner = parse_login(owner)?;
    if kind == LIKES_SUFFIX {
        return Some(CollectionId::Likes { owner });
    }
    let kind = kind.parse().ok()?;
    Some(CollectionId::Playlist(PlaylistAddress::Numbered {
        owner,
        kind,
    }))
}

/// Почту Яндекса сводим к логину. Чужую не трогаем: имя до `@` там принадлежит другому человеку.
fn parse_login(input: &str) -> Option<String> {
    let login = match input.split_once('@') {
        Some((login, domain)) if domain == "ya.ru" || domain.starts_with("yandex.") => login,
        Some(_) => return None,
        None => input,
    };
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    let valid = login.starts_with(|first: char| first.is_ascii_alphanumeric())
        && !login.starts_with("music.yandex.")
        && login.bytes().all(allowed);
    valid.then(|| login.to_owned())
}

fn is_uuid(input: &str) -> bool {
    let uuid = input.rsplit_once('.').map_or(input, |(_, uuid)| uuid);
    uuid.len() == 36
        && input
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "lk.00000000-1111-2222-3333-444444444444";

    #[test]
    fn reads_profiles() {
        for input in [
            "some.user",
            " some.user@yandex.ru ",
            "https://music.yandex.ru/users/some.user",
            "music.yandex.by/users/some.user/playlists?utm_source=web",
            "https://music.yandex.com/users/some.user/tracks/",
        ] {
            let expected = Address::Profile("some.user".into());
            assert_eq!(parse_address(input), Some(expected), "{input}");
        }
    }

    #[test]
    fn reads_playlists() {
        for input in [
            "https://music.yandex.ru/users/some.user/playlists/1000?utm_medium=copy_link",
            "https://music.yandex.ru/iframe/#playlist/some.user/1000",
            "https://music.yandex.ru/iframe/playlist/some.user/1000",
        ] {
            let expected = Address::Playlist(PlaylistAddress::Numbered {
                owner: "some.user".into(),
                kind: 1000,
            });
            assert_eq!(parse_address(input), Some(expected), "{input}");
        }
        for uuid in [UUID, &UUID[3..]] {
            let expected = Address::Playlist(PlaylistAddress::Uuid(uuid.into()));
            let link = format!("https://music.yandex.ru/playlists/{uuid}?utm_source=x");
            assert_eq!(parse_address(&link), Some(expected));
        }
    }

    #[test]
    fn rejects_foreign_and_unsafe_input() {
        for input in [
            "",
            "..",
            "user name",
            "user@gmail.com",
            "https://music.yandex.ru",
            "https://music.yandex.ru/album/1/track/2",
            "https://music.yandex.ru/users/../playlists/3",
            "https://music.yandex.ru/playlists/short",
            "https://example.com/users/some.user",
        ] {
            assert_eq!(parse_address(input), None, "{input}");
        }
    }
}
