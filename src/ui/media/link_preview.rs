//! A preview of a link, made on this device before sending so receivers never reach the site:
//! the page's Open Graph title, description and image, with a thumbnail of 8 KB at most.

use std::time::Duration;

use buccanet_sdk::LinkPreview;

use super::prepare;

/// How long fetching may take, and the most read of a page and of its image.
const TIMEOUT: Duration = Duration::from_secs(6);
const PAGE_MAX: usize = 512 * 1024;
const IMAGE_MAX: usize = 4 * 1024 * 1024;
const TITLE_MAX: usize = 200;
const DESCRIPTION_MAX: usize = 500;

/// What a page says about itself.
#[derive(Debug, Default, PartialEq)]
pub struct PageInfo {
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
}

/// Fetches the page and its image. Runs on the SDK's runtime.
pub async fn fetch(url: &str) -> Result<LinkPreview, String> {
    let client =
        reqwest::Client::builder().timeout(TIMEOUT).user_agent("Buccanet link preview").build().map_err(|error| error.to_string())?;
    let page = read(&client, url, PAGE_MAX).await?;
    let info = parse(&String::from_utf8_lossy(&page));
    let thumbnail = match info.image.as_deref().and_then(|image| absolute(url, image)) {
        Some(image) => read(&client, &image, IMAGE_MAX)
            .await
            .ok()
            .and_then(|bytes| prepare::load_image(&bytes).ok())
            .and_then(|picture| prepare::thumbnail(&picture).ok()),
        None => None,
    };
    let cut = |text: Option<String>, max: usize| text.map(|text| text.chars().take(max).collect::<String>());
    let preview = LinkPreview {
        url: url.to_string(),
        title: cut(info.title, TITLE_MAX),
        description: cut(info.description, DESCRIPTION_MAX),
        thumbnail: thumbnail.unwrap_or_default(),
    };
    if preview.title.is_none() && preview.description.is_none() {
        return Err("this page describes nothing".into());
    }
    Ok(preview)
}

/// Reads up to `max` bytes of a response.
async fn read(client: &reqwest::Client, url: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut response =
        client.get(url).send().await.map_err(|error| error.to_string())?.error_for_status().map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= max {
            bytes.truncate(max);
            break;
        }
    }
    Ok(bytes)
}

/// An address relative to the page, made whole.
fn absolute(page: &str, link: &str) -> Option<String> {
    if link.starts_with("https://") || link.starts_with("http://") {
        return Some(link.to_string());
    }
    let origin_end =
        page.find("://").map(|at| at + 3).and_then(|start| page[start..].find('/').map(|slash| start + slash)).unwrap_or(page.len());
    link.starts_with('/').then(|| format!("{}{link}", &page[..origin_end]))
}

/// The Open Graph title, description and image of a page, falling back on its `<title>` and
/// description.
pub fn parse(html: &str) -> PageInfo {
    let mut info = PageInfo::default();
    for tag in html.split('<').filter(|tag| tag.trim_start().to_lowercase().starts_with("meta")) {
        let (Some(name), Some(content)) = (attribute(tag, "property").or_else(|| attribute(tag, "name")), attribute(tag, "content")) else {
            continue;
        };
        let content = unescape(&content);
        match name.to_lowercase().as_str() {
            "og:title" => info.title = Some(content),
            "og:description" => info.description = Some(content),
            "description" if info.description.is_none() => info.description = Some(content),
            "og:image" => info.image = Some(content),
            _ => {}
        }
    }
    if info.title.is_none() {
        let lower = html.to_lowercase();
        if let (Some(start), Some(end)) = (lower.find("<title>"), lower.find("</title>")) {
            info.title = Some(unescape(html[start + 7..end].trim())).filter(|title| !title.is_empty());
        }
    }
    info
}

/// The value of `name="value"` or `name='value'` in a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let quote = tag[at..].chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let rest = &tag[at + 1..];
    Some(rest[..rest.find(quote)?].to_string())
}

fn unescape(text: &str) -> String {
    text.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_graph_tags_come_first_and_the_title_tag_fills_in() {
        let html = r#"<html><head><title>Plain</title><meta property="og:title" content="Launch &amp; land">
            <meta name='description' content='A trip'><meta property="og:image" content="/pic.png"></head>"#;
        assert_eq!(
            parse(html),
            PageInfo { title: Some("Launch & land".into()), description: Some("A trip".into()), image: Some("/pic.png".into()) }
        );
        assert_eq!(parse("<title> Only this </title>").title.as_deref(), Some("Only this"));
    }

    #[test]
    fn relative_images_join_the_page_origin() {
        assert_eq!(absolute("https://a.io/x/y", "/pic.png").as_deref(), Some("https://a.io/pic.png"));
        assert_eq!(absolute("https://a.io/x", "https://cdn.io/p.png").as_deref(), Some("https://cdn.io/p.png"));
        assert_eq!(absolute("https://a.io/x", "pic.png"), None);
    }
}
