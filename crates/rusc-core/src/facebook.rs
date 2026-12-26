//! Fotos dos posts do Facebook, que o yt-dlp não informa.
//!
//! A página que o Facebook manda aos navegadores traz os dados do post em JSON,
//! com as fotos (reduzidas); a de cada foto traz o tamanho original. Sem login
//! ele às vezes nega a da foto, e vale a reduzida, ou só manda a página simples, com a prévia usada ao compartilhar o link:
//! nesse caso vale a prévia, que é uma foto só e pode ser reduzida.

use anyhow::{Context, Result, bail};
use reqwest::{Client, Url, header};
use rusc_i18n::t;
use serde_json::Value;
use std::collections::HashSet;

use crate::http;
use crate::photos::Photo;

const ROOT: &str = "https://www.facebook.com";
/// Maior página que vale examinar.
const MAX_PAGE: usize = 16 * 1024 * 1024;
/// Limite de fotos de um post.
const MAX_PHOTOS: usize = 100;
/// Com outro nome o Facebook manda a página simples.
const BROWSER: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";

/// O que o post tem, fora os vídeos.
#[derive(Debug, Default, PartialEq)]
pub struct Post {
    pub author: Option<String>,
    pub id: Option<String>,
    pub photos: Vec<Photo>,
    /// Quantos vídeos vêm junto com as fotos.
    pub videos: usize,
}

struct Page {
    /// Endereço final, depois dos redirecionamentos.
    url: Url,
    html: String,
}

/// Lê o post. `has_video`: o yt-dlp já achou um vídeo nele, então a prévia não
/// seria uma foto.
pub async fn read(url: &str, has_video: bool) -> Result<Post> {
    read_from(ROOT, url, has_video).await
}

async fn read_from(root: &str, url: &str, has_video: bool) -> Result<Post> {
    let client = http::build_client()?;
    // Se esta página falhar, a simples ainda pode servir.
    let full = get(&client, url, true).await.ok();
    if let Some((page, album)) = full.as_ref().and_then(|p| Some((p, album(p)?))) {
        let mut post = names(page);
        collect(&client, root, album, &mut post).await?;
        return Ok(post);
    }
    if has_video {
        return Ok(Post::default());
    }
    if let Some(post) = full.as_ref().and_then(preview) {
        return Ok(post);
    }
    let simple = get(&client, url, false).await?;
    Ok(preview(&simple).unwrap_or_default())
}

async fn get(client: &Client, url: &str, browser: bool) -> Result<Page> {
    let mut req = client.get(url);
    if browser {
        req = req
            .header(header::USER_AGENT, BROWSER)
            .header(header::ACCEPT, "text/html,application/xhtml+xml,*/*;q=0.8")
            .header(header::ACCEPT_LANGUAGE, "pt-BR,pt;q=0.9,en;q=0.8")
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .header("Sec-Fetch-Site", "none");
    }
    let mut resp = req.send().await.with_context(|| t!("falha ao conectar"))?;
    if !resp.status().is_success() {
        bail!("{}", http::describe_status(resp.status()));
    }
    let url = resp.url().clone();
    if ["/login", "/checkpoint"]
        .iter()
        .any(|p| url.path().starts_with(p))
    {
        bail!(t!("o Facebook exige login para este post"));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.with_context(|| t!("a conexão caiu"))? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_PAGE {
            bail!(t!("a página do post é grande demais"));
        }
    }
    let html = String::from_utf8_lossy(&body).into_owned();
    Ok(Page { url, html })
}

/// Fotos citadas na página do post, ainda sem o tamanho original.
#[derive(Debug, Default, PartialEq)]
struct Album {
    /// (id, endereço da imagem mostrada na página)
    photos: Vec<(String, Option<String>)>,
    videos: usize,
    /// Itens do post; a página só mostra os primeiros.
    count: usize,
    /// Conjunto a que as fotos pertencem.
    set: Option<String>,
}

/// Busca o tamanho original de cada foto e as que a página não mostra.
async fn collect(client: &Client, root: &str, album: Album, post: &mut Post) -> Result<()> {
    let Album {
        photos: mut list,
        videos,
        count,
        set,
    } = album;
    let mut seen: HashSet<String> = list.iter().map(|p| p.0.clone()).collect();
    let count = count.min(MAX_PHOTOS);
    let mut n = 0;
    while n < list.len() {
        let (id, shown) = list[n].clone();
        n += 1;
        let link = Url::parse_with_params(
            &format!("{root}/photo/"),
            [("fbid", id.as_str()), ("set", set.as_deref().unwrap_or(""))],
        )?;
        let page = get(client, link.as_str(), true).await.ok();
        let data = page.map(|p| data(&p.html)).unwrap_or_default();
        let original = data.iter().find_map(|j| photo_image(j, &id));
        let photo: Photo = original.into_iter().chain(shown).collect();
        if photo.is_empty() {
            bail!(t!(
                "o Facebook não mostrou uma das fotos deste post sem login"
            ));
        }
        post.photos.push(photo);
        if n == list.len() && list.len() + videos < count {
            let next = data.iter().find_map(next_photo);
            if let Some(next) = next.filter(|id| seen.insert(id.clone())) {
                list.push((next, None));
            }
        }
    }
    let got = list.len() + videos;
    if got < count {
        bail!(t!(
            "o Facebook só mostrou {got} dos {count} itens deste post sem login",
            got,
            count
        ));
    }
    post.videos = videos;
    Ok(())
}

/// Dados em JSON embutidos na página.
fn data(html: &str) -> Vec<Value> {
    html.split("<script type=\"application/json\"")
        .skip(1)
        .filter_map(|s| s.split_once('>')?.1.split_once("</script>"))
        .filter_map(|(json, _)| serde_json::from_str(json).ok())
        .collect()
}

/// O primeiro resultado de `f` em qualquer nível, de fora para dentro.
fn search<'a, T>(json: &'a Value, f: &impl Fn(&'a Value) -> Option<T>) -> Option<T> {
    f(json).or_else(|| match json {
        Value::Array(list) => list.iter().find_map(|v| search(v, f)),
        Value::Object(map) => map.values().find_map(|v| search(v, f)),
        _ => None,
    })
}

/// As fotos do post do link. A página traz também outros posts do autor e
/// comentários com foto: só vale o que tiver o número pedido.
fn album(page: &Page) -> Option<Album> {
    let data = data(&page.html);
    if let Some(id) = photo_id(&page.url) {
        // Link de uma foto, não do post.
        let shown = data.iter().find_map(|j| photo_image(j, &id))?;
        return Some(Album {
            photos: vec![(id, Some(shown))],
            count: 1,
            ..Album::default()
        });
    }
    let id = post_id(page)?;
    let story = |v: &Value| {
        if v.get("post_id")?.as_str()? != id {
            return None;
        }
        v.get("attachments")?.as_array()?.iter().find_map(attached)
    };
    data.iter().find_map(|j| search(j, &story))
}

/// As fotos de um anexo do post: várias ou uma só.
fn attached(v: &Value) -> Option<Album> {
    // Fora de `styles`, a foto vem só com o número.
    let v = v.pointer("/styles/attachment")?;
    let is = |m: &Value, kind: &str| m["__typename"] == kind;
    let photo = |m: &Value| Some((m["id"].as_str()?.to_owned(), largest(m)));
    let subs = &v["all_subattachments"];
    if let Some(nodes) = subs["nodes"].as_array().filter(|n| !n.is_empty()) {
        let media = || nodes.iter().map(|n| &n["media"]);
        let photos: Vec<_> = media()
            .filter(|m| is(m, "Photo"))
            .filter_map(photo)
            .collect();
        return (!photos.is_empty()).then(|| Album {
            photos,
            videos: media().filter(|m| is(m, "Video")).count(),
            count: (subs["count"].as_u64().unwrap_or(0) as usize).max(nodes.len()),
            set: v["mediaset_token"].as_str().map(str::to_owned),
        });
    }
    let media = v.get("media").filter(|m| is(m, "Photo"))?;
    let url = media["url"].as_str().and_then(|u| Url::parse(u).ok());
    Some(Album {
        photos: vec![photo(media)?],
        count: 1,
        set: url.and_then(|u| {
            let set = u.query_pairs().find(|(k, _)| k == "set")?;
            Some(set.1.into_owned())
        }),
        ..Album::default()
    })
}

/// A maior imagem de uma foto (`image`, `photo_image`, `viewer_image`...).
fn largest(photo: &Value) -> Option<String> {
    let size = |i: &Value| i["width"].as_u64().unwrap_or(0) * i["height"].as_u64().unwrap_or(0);
    photo
        .as_object()?
        .values()
        .filter(|i| i["uri"].is_string())
        .max_by_key(|i| size(i))
        .and_then(|i| i["uri"].as_str())
        .map(str::to_owned)
}

/// A maior imagem da foto `id`, que pode aparecer em vários pontos da página.
fn photo_image(json: &Value, id: &str) -> Option<String> {
    search(json, &|v| {
        (v.get("id")?.as_str()? == id && v.get("image")?["uri"].is_string()).then(|| largest(v))?
    })
}

fn next_photo(json: &Value) -> Option<String> {
    search(json, &|v| {
        let next = v.get("nextMediaAfterNodeId")?;
        (next["__typename"] == "Photo").then(|| next["id"].as_str().map(str::to_owned))?
    })
}

/// Id nos links de uma foto: `photo/?fbid=1`, `photo.php?fbid=1`,
/// `autor/photos/legenda/1`.
fn photo_id(url: &Url) -> Option<String> {
    let parts: Vec<&str> = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    match parts[..] {
        ["photo" | "photo.php"] => query(url, "fbid"),
        [_, "photos", .., id] if is_number(id) => Some(id.to_owned()),
        _ => None,
    }
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn query(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, v)| k == key && is_number(v))
        .map(|(_, v)| v.into_owned())
}

/// Número do post, no endereço final ou no que a página informa.
fn post_id(page: &Page) -> Option<String> {
    let in_url = |url: &Url| {
        let last = |u: &Url| {
            let id = u.path_segments()?.rfind(|p| !p.is_empty())?;
            is_number(id).then(|| id.to_owned())
        };
        query(url, "story_fbid")
            .or_else(|| photo_id(url))
            .or_else(|| last(url))
    };
    in_url(&page.url).or_else(|| in_url(&Url::parse(&meta(&page.html, "og:url")?).ok()?))
}

/// Autor e número do post.
fn names(page: &Page) -> Post {
    let data = data(&page.html);
    let id = post_id(page);
    let name = |v: &Value| Some(v.get("name")?.as_str()?.to_owned());
    // De quem é o post ou, num link de foto, a foto.
    let author = |v: &Value| {
        let this = |k: &str| v.get(k).is_some_and(|i| i.as_str() == id.as_deref());
        if this("post_id") {
            name(v.get("actors")?.get(0)?)
        } else if this("id") {
            name(v.get("owner")?)
        } else {
            None
        }
    };
    let author = id
        .as_ref()
        .and_then(|_| data.iter().find_map(|j| search(j, &author)))
        .or_else(|| meta(&page.html, "og:title"));
    Post {
        author,
        id,
        ..Post::default()
    }
}

/// O post pela prévia do link, se ela for mesmo uma foto dele.
fn preview(page: &Page) -> Option<Post> {
    let image = meta(&page.html, "og:image")?;
    // `t15.` são capas de vídeo e `-1`, fotos de perfil (post só de texto).
    let kind = Url::parse(&image).ok()?;
    let is_photo = kind.path_segments()?.any(|p| {
        p.starts_with('t') && !p.starts_with("t15.") && p.contains('.') && {
            let group = p.rsplit_once('-').map_or("", |s| s.1);
            is_number(group) && group != "1"
        }
    });
    let is_video = meta(&page.html, "og:video").is_some()
        || meta(&page.html, "og:url")
            .is_some_and(|u| u.contains("/videos/") || u.contains("/reel/"));
    if !is_photo || is_video {
        return None;
    }
    Some(Post {
        photos: vec![vec![image]],
        ..names(page)
    })
}

/// Conteúdo de `<meta property="..." content="...">`.
fn meta(html: &str, property: &str) -> Option<String> {
    let tag = format!("<meta property=\"{property}\" content=\"");
    let text = html.split_once(&tag)?.1.split_once('"')?.0;
    Some(unescape(text)).filter(|t| !t.is_empty())
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let decoded = after.split_once(';').and_then(|(name, tail)| {
            let c = match name {
                "amp" => '&',
                "quot" => '"',
                "lt" => '<',
                "gt" => '>',
                _ => {
                    let code = name.strip_prefix('#')?;
                    let code = match code.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, tail))
        });
        match decoded {
            Some((c, tail)) => {
                out.push(c);
                rest = tail;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn page(url: &str, html: &str) -> Page {
        Page {
            url: Url::parse(url).unwrap(),
            html: html.to_owned(),
        }
    }

    fn simple(image: &str, extra: &str) -> String {
        format!(
            r#"<html><meta property="og:title" content="Etl&#xe2;ndia IV" />
            <meta property="og:url" content="https://www.facebook.com/E/posts/caf%C3%A9/178/" />
            <meta property="og:image" content="{image}" />{extra}"#
        )
    }

    #[test]
    fn reads_the_preview() {
        let link = "https://www.facebook.com/story.php?story_fbid=178&id=1";
        let photo = "https://s.fbcdn.net/v/t39.99422-6/9_n.png?stp=dst&amp;ctp=p600x600";
        let post = preview(&page(link, &simple(photo, ""))).unwrap();
        assert_eq!(post.author.as_deref(), Some("Etlândia IV"));
        assert_eq!(post.id.as_deref(), Some("178"));
        assert_eq!(
            post.photos,
            [["https://s.fbcdn.net/v/t39.99422-6/9_n.png?stp=dst&ctp=p600x600"]]
        );
        // Foto de perfil, capa de vídeo e imagem do próprio site não servem.
        for image in [
            "https://s.fbcdn.net/v/t39.30808-1/9_n.jpg",
            "https://s.fbcdn.net/v/t15.5256-10/9_n.jpg",
            "https://static.xx.fbcdn.net/rsrc.php/v1/yl/r/a.jpg",
        ] {
            assert_eq!(preview(&page(link, &simple(image, ""))), None, "{image}");
        }
        let video = r#"<meta property="og:video" content="https://v" />"#;
        assert_eq!(preview(&page(link, &simple(photo, video))), None);
        // Sem número no endereço, vale o da página.
        let share = page("https://www.facebook.com/share/p/abc/", &simple(photo, ""));
        assert_eq!(post_id(&share).as_deref(), Some("178"));
    }

    #[test]
    fn unescapes_html() {
        assert_eq!(
            unescape("a &amp;&#38;&#x26; b & c &x; &"),
            "a &&& b & c &x; &"
        );
    }

    fn script(json: &str) -> String {
        format!(r#"<script type="application/json" data-sjs>{json}</script>"#)
    }

    /// Serve um post com 3 fotos, das quais a página mostra 2.
    async fn server(last: &'static str) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = req.split_whitespace().nth(1).unwrap_or_default();
                let photo = |id: u8, next: &str| {
                    script(&format!(
                        r#"{{"a": [{{"currMedia": {{"__typename": "Photo", "id": "{id}",
                        "image": {{"uri": "https://cdn/{id}-grande", "width": 9, "height": 9}}}},
                        "nextMediaAfterNodeId": {next}}}]}}"#
                    ))
                };
                let browser = req.contains("Firefox");
                let body = match path {
                    "/post" if browser => {
                        script(
                            r#"{"outro": {"post_id": "7", "attachments": [{"styles":
                            {"attachment": {"media": {"__typename": "Photo", "id": "70",
                            "photo_image": {"uri": "https://cdn/70"}}}}}]}}"#,
                        ) + &script(
                            r#"{"story": {"post_id": "178", "actors": [{"name": "Ana"}],
                            "attachments": [{"styles": {"attachment": {"mediaset_token": "pcb.178",
                            "all_subattachments": {"count": 3, "nodes": [
                            {"media": {"__typename": "Photo", "id": "1", "image": {"uri": "https://cdn/1"}}},
                            {"media": {"__typename": "Photo", "id": "2", "image": {"uri": "https://cdn/2"}}}
                            ]}}}}]}}"#,
                        ) + &simple("https://cdn/t39.1-6/x", "")
                    }
                    "/previa" if !browser => simple("https://cdn/t39.1-6/x", ""),
                    "/photo/?fbid=2&set=pcb.178" => {
                        photo(2, r#"{"__typename": "Photo", "id": "3"}"#)
                    }
                    "/photo/?fbid=3&set=pcb.178" => last.to_owned() + &photo(3, "null"),
                    _ => String::new(),
                };
                let status = if path.contains("fbid=3") && last == "404" {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all((head + &body).as_bytes()).await;
            }
        });
        root
    }

    #[tokio::test]
    async fn reads_every_photo() {
        let root = server("").await;
        let post = read_from(&root, &format!("{root}/post"), false)
            .await
            .unwrap();
        assert_eq!(post.author.as_deref(), Some("Ana"));
        assert_eq!(post.id.as_deref(), Some("178"));
        // A página da primeira falhou: fica a imagem mostrada no post.
        assert_eq!(
            post.photos,
            [
                vec!["https://cdn/1"],
                vec!["https://cdn/2-grande", "https://cdn/2"],
                vec!["https://cdn/3-grande"],
            ]
        );
        // Só a página simples: a prévia, a menos que o post seja de vídeo.
        let link = format!("{root}/previa");
        let post = read_from(&root, &link, false).await.unwrap();
        assert_eq!(post.photos, [["https://cdn/t39.1-6/x"]]);
        assert_eq!(
            read_from(&root, &link, true).await.unwrap(),
            Post::default()
        );
        let nothing = read_from(&root, &format!("{root}/nada"), false)
            .await
            .unwrap();
        assert!(nothing.photos.is_empty());
    }

    #[tokio::test]
    async fn incomplete_albums_fail() {
        let root = server("404").await;
        let error = read_from(&root, &format!("{root}/post"), false).await;
        assert!(error.is_err());
    }

    #[test]
    fn reads_photo_links() {
        let html = script(
            r#"{"currMedia": {"id": "5", "image": {"uri": "https://cdn/5"}, "owner": {"name": "Rui"}}}"#,
        );
        for link in [
            "https://www.facebook.com/photo/?fbid=5&set=a.1",
            "https://www.facebook.com/photo.php?fbid=5",
            "https://www.facebook.com/rui/photos/a.1/5/",
        ] {
            let page = page(link, &html);
            let album = album(&page).unwrap();
            assert_eq!(
                album.photos,
                [("5".to_owned(), Some("https://cdn/5".to_owned()))]
            );
            let post = names(&page);
            assert_eq!(
                (post.author.as_deref(), post.id.as_deref()),
                (Some("Rui"), Some("5"))
            );
        }
    }
}
