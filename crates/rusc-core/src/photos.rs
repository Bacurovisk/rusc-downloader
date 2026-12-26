//! Fotos dos posts de redes sociais.
//!
//! Quem fala com a rede é o yt-dlp (ver [`crate::video`]): no Instagram e no
//! Pinterest ele já informa as imagens; no X e no TikTok, elas são tiradas das
//! respostas que ele recebeu e gravou. Aqui as imagens são achadas e baixadas.

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use reqwest::{Client, Url, header};
use rusc_i18n::t;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

use crate::http;
use crate::ratelimit::RateLimiter;

/// Endereços da mesma foto, do preferido ao último.
pub type Photo = Vec<String>;

/// Tentativas por foto.
const ATTEMPTS: u32 = 3;
/// Maior resposta gravada que vale examinar.
const MAX_PAGE: u64 = 16 * 1024 * 1024;

/// Fotos do post nas respostas (`*.dump`) que o yt-dlp gravou em `dir`.
pub fn in_pages(dir: &Path, url: &str) -> Vec<Photo> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let pages = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "dump"))
        .filter(|e| e.metadata().is_ok_and(|m| m.len() <= MAX_PAGE))
        .filter_map(|e| std::fs::read(e.path()).ok());
    let post = post_id(url);
    for page in pages {
        let text = String::from_utf8_lossy(&page);
        let found = match (tiktok_post(&text), &post) {
            (Some(post), _) => tiktok_photos(&post),
            (None, Some(id)) => serde_json::from_str(&text)
                .ok()
                .and_then(|json| find_tweet(&json, id).map(x_photos))
                .unwrap_or_default(),
            (None, None) => Vec::new(),
        };
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

/// Id num link `x.com/autor/status/id`.
fn post_id(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let mut parts = url.path_segments()?;
    parts.find(|p| *p == "status")?;
    parts.next().map(str::to_owned)
}

/// O objeto do post, em qualquer nível da resposta do X.
fn find_tweet<'a>(json: &'a Value, id: &str) -> Option<&'a Value> {
    let has_media = json.get("extended_entities").is_some() || json.get("mediaDetails").is_some();
    if has_media && json.get("id_str").and_then(Value::as_str) == Some(id) {
        return Some(json);
    }
    match json {
        Value::Array(list) => list.iter().find_map(|v| find_tweet(v, id)),
        Value::Object(map) => map.values().find_map(|v| find_tweet(v, id)),
        _ => None,
    }
}

fn x_photos(tweet: &Value) -> Vec<Photo> {
    let media = tweet
        .pointer("/extended_entities/media")
        .or_else(|| tweet.get("mediaDetails"))
        .and_then(Value::as_array);
    media
        .into_iter()
        .flatten()
        .filter(|m| m["type"] == "photo")
        .filter_map(|m| m["media_url_https"].as_str())
        // O tamanho original; sem ele, o padrão.
        .map(|u| vec![format!("{u}?name=orig"), u.to_owned()])
        .collect()
}

/// Dados do post embutidos na página do TikTok.
fn tiktok_post(html: &str) -> Option<Value> {
    let start = html.find("id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\"")?;
    let json = html[start..].split_once('>')?.1.split_once("</script>")?.0;
    let mut data: Value = serde_json::from_str(json).ok()?;
    let post = data.pointer_mut("/__DEFAULT_SCOPE__/webapp.video-detail/itemInfo/itemStruct")?;
    Some(post.take())
}

fn tiktok_photos(post: &Value) -> Vec<Photo> {
    let images = post.pointer("/imagePost/images").and_then(Value::as_array);
    images
        .into_iter()
        .flatten()
        .filter_map(|i| i.pointer("/imageURL/urlList")?.as_array())
        .map(|urls| {
            let urls = urls.iter().filter_map(Value::as_str);
            urls.map(str::to_owned).collect::<Photo>()
        })
        .filter(|urls| !urls.is_empty())
        .collect()
}

/// Link que o yt-dlp entende: ele não abre os de foto do TikTok, mas aceita o
/// mesmo post como vídeo. Os links curtos precisam ser seguidos para saber.
pub async fn canonical_link(url: &str) -> String {
    let short = |u: &Url| {
        let host = u.host_str().unwrap_or_default();
        matches!(host, "vm.tiktok.com" | "vt.tiktok.com")
            || (is_tiktok(u) && u.path().starts_with("/t/"))
    };
    let Ok(mut link) = Url::parse(url) else {
        return url.to_owned();
    };
    for _ in 0..3 {
        if !short(&link) {
            break;
        }
        match redirect(&link).await {
            Ok(next) => link = next,
            // O yt-dlp tenta do jeito dele e explica o erro.
            Err(_) => return url.to_owned(),
        }
    }
    tiktok_as_video(&link).unwrap_or_else(|| url.to_owned())
}

fn is_tiktok(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("tiktok.com" | "www.tiktok.com" | "m.tiktok.com")
    )
}

fn tiktok_as_video(url: &Url) -> Option<String> {
    let parts: Vec<&str> = url.path_segments()?.collect();
    match parts[..] {
        [author, "photo", id, ..] if is_tiktok(url) => {
            Some(format!("https://www.tiktok.com/{author}/video/{id}"))
        }
        _ => None,
    }
}

async fn redirect(url: &Url) -> Result<Url> {
    let resp = http::build_no_redirect_client()?
        .head(url.clone())
        // Como o yt-dlp: sem isso o TikTok pode mandar para a página inicial.
        .header(header::USER_AGENT, "facebookexternalhit/1.1")
        .send()
        .await?;
    let next = resp
        .headers()
        .get(header::LOCATION)
        .with_context(|| t!("sem destino"))?;
    Ok(url.join(next.to_str()?)?)
}

/// Baixa a foto para `stem` + extensão. `progress` recebe cada pedaço.
pub async fn fetch(
    client: &Client,
    limiter: &RateLimiter,
    photo: &Photo,
    stem: &Path,
    mut progress: impl FnMut(u64),
) -> Result<PathBuf> {
    let mut error = anyhow!(t!("foto sem endereço"));
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        for url in photo {
            match fetch_one(client, limiter, url, stem, &mut progress).await {
                Ok(path) => return Ok(path),
                Err(e) => error = e,
            }
        }
    }
    Err(error.context(t!("não foi possível baixar uma das fotos")))
}

async fn fetch_one(
    client: &Client,
    limiter: &RateLimiter,
    url: &str,
    stem: &Path,
    progress: &mut impl FnMut(u64),
) -> Result<PathBuf> {
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| t!("falha ao conectar"))?;
    if !resp.status().is_success() {
        bail!("{}", http::describe_status(resp.status()));
    }
    let kind = resp.headers().get(header::CONTENT_TYPE);
    let ext = kind
        .and_then(|v| v.to_str().ok())
        .and_then(extension)
        .with_context(|| t!("a rede não devolveu uma imagem"))?;
    // Não `with_extension`: o nome pode ter pontos.
    let mut path = stem.as_os_str().to_owned();
    path.push(format!(".{ext}"));
    let path = PathBuf::from(path);
    let size = resp.content_length();
    let mut file = tokio::fs::File::create(&path)
        .await
        .with_context(|| t!("não foi possível criar {path}", path = path.display()))?;
    let mut done = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.with_context(|| t!("a conexão caiu durante o download"))?;
        limiter.acquire(chunk.len()).await;
        file.write_all(&chunk)
            .await
            .with_context(|| t!("falha ao gravar"))?;
        done += chunk.len() as u64;
        progress(chunk.len() as u64);
    }
    file.flush().await.with_context(|| t!("falha ao gravar"))?;
    if done == 0 || size.is_some_and(|s| s != done) {
        bail!(t!("a foto veio incompleta"));
    }
    Ok(path)
}

fn extension(content_type: &str) -> Option<&'static str> {
    match content_type.split(';').next()?.trim() {
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/avif" => Some("avif"),
        "image/heic" => Some("heic"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_x_photos() {
        let dir = tempfile::tempdir().unwrap();
        let tweet = |id: &str, media: &str| {
            format!(
                r#"{{"legacy": {{"id_str": "{id}", "extended_entities": {{"media": [{media}]}}}}}}"#
            )
        };
        let photo = |n: u8| {
            format!(
                r#"{{"type": "photo", "media_url_https": "https://pbs.twimg.com/media/{n}.jpg"}}"#
            )
        };
        // O post citado também vem na resposta, mas não é dele.
        let json = format!(
            r#"{{"data": {{"citado": {}, "result": {}}}}}"#,
            tweet("7", &photo(9)),
            tweet(
                "5",
                &format!(
                    r#"{}, {{"type": "video", "media_url_https": "https://v"}}, {}"#,
                    photo(1),
                    photo(2)
                )
            )
        );
        std::fs::write(dir.path().join("a.dump"), "{\"guest_token\": \"1\"}").unwrap();
        std::fs::write(dir.path().join("b.dump"), json).unwrap();
        let found = in_pages(dir.path(), "https://x.com/alguem/status/5?s=20");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0][0], "https://pbs.twimg.com/media/1.jpg?name=orig");
        assert_eq!(found[1][1], "https://pbs.twimg.com/media/2.jpg");
        assert!(in_pages(dir.path(), "https://x.com/alguem/status/8").is_empty());
        assert!(in_pages(&dir.path().join("nada"), "https://x.com/a/status/5").is_empty());
    }

    #[test]
    fn finds_tiktok_photos() {
        let dir = tempfile::tempdir().unwrap();
        let html = r#"<script id="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">
            {"__DEFAULT_SCOPE__": {"webapp.video-detail": {"itemInfo": {"itemStruct": {"id": "1",
            "imagePost": {"images": [{"imageURL": {"urlList": ["https://a/1", "https://b/1"]}},
            {"imageURL": {"urlList": []}}]}}}}}}</script><script>x</script>"#;
        std::fs::write(dir.path().join("a.dump"), html).unwrap();
        let found = in_pages(dir.path(), "https://www.tiktok.com/@a/video/1");
        assert_eq!(found, [["https://a/1", "https://b/1"]]);
    }

    #[tokio::test]
    async fn rewrites_tiktok_photo_links() {
        for (from, to) in [
            (
                "https://www.tiktok.com/@a.b/photo/12?lang=pt",
                "https://www.tiktok.com/@a.b/video/12",
            ),
            (
                "https://m.tiktok.com/@a/photo/12",
                "https://www.tiktok.com/@a/video/12",
            ),
            (
                "https://www.tiktok.com/@a/video/12?x=1",
                "https://www.tiktok.com/@a/video/12?x=1",
            ),
            (
                "https://x.com/a/status/1/photo/2",
                "https://x.com/a/status/1/photo/2",
            ),
        ] {
            assert_eq!(canonical_link(from).await, to);
        }
    }

    #[test]
    fn image_types() {
        assert_eq!(extension("image/jpeg; charset=x"), Some("jpg"));
        assert_eq!(extension("text/html"), None);
    }
}
