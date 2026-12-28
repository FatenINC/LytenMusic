//! Ответы каталогов: просит их сжатыми и считает байты, которые пришли из сети.
//! Поиск YouTube без сжатия весит 340 КБ, со сжатием — 36 КБ.
//! Счётчик один на программу: сеть у неё тоже одна.

use std::{
    io::Read,
    sync::atomic::{AtomicU64, Ordering},
};

use reqwest::{RequestBuilder, Response, header};

/// Больше любого ответа каталога: сжатый мусор не займёт всю память.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

static RECEIVED: AtomicU64 = AtomicU64::new(0);

/// Просит сжатый ответ. Читать его нужно через [`body`].
pub fn packed(request: RequestBuilder) -> RequestBuilder {
    request.header(header::ACCEPT_ENCODING, "gzip")
}

/// Тело ответа, распакованное.
pub async fn body(answer: Response) -> reqwest::Result<Vec<u8>> {
    let encoding = answer.headers().get(header::CONTENT_ENCODING);
    let is_packed = encoding.is_some_and(|value| value == "gzip");
    let bytes = answer.bytes().await?;
    count(bytes.len());
    // Испорченное тело не разберёт и тот, кто его просил: ошибка будет о незнакомом ответе.
    let unpacked = is_packed.then(|| unpack(&bytes)).flatten();
    Ok(unpacked.unwrap_or_else(|| bytes.into()))
}

pub fn count(bytes: usize) {
    RECEIVED.fetch_add(bytes as u64, Ordering::Relaxed);
}

/// Сколько пришло с прошлого вопроса.
pub fn take_received() -> u64 {
    RECEIVED.swap(0, Ordering::Relaxed)
}

fn unpack(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len() * 8);
    let mut reader = flate2::read::MultiGzDecoder::new(bytes).take(MAX_BYTES);
    reader.read_to_end(&mut out).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::unpack;

    #[test]
    fn packed_answer_is_read_and_broken_is_not() {
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        packer.write_all(b"{\"a\":1}").unwrap();
        let packed = packer.finish().unwrap();
        assert_eq!(unpack(&packed).unwrap(), b"{\"a\":1}");
        assert!(unpack(&packed[..packed.len() - 9]).is_none());
    }
}
