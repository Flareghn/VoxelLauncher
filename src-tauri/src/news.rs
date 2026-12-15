//! Стрічка новин і патчноутів: JSON-фід (основний формат) або RSS з фолбеком.
//! URL налаштовується в конфігу — за замовчуванням офіційний фід Voxel.

use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct NewsItem {
    pub title: String,
    pub text: String,
    pub date: String,
    pub url: String,
}

pub const DEFAULT_FEED: &str = "https://voxeler.app/feed.json";

pub fn fetch(url: &str) -> Result<Vec<NewsItem>, String> {
    let resp = crate::downloader::client()
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .map_err(|e| format!("Фід недоступний: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Фід: HTTP {}", resp.status()));
    }
    let body = resp.text().map_err(|e| e.to_string())?;
    let trimmed = body.trim_start();
    if trimmed.starts_with('<') {
        parse_rss(&body)
    } else {
        parse_json(&body)
    }
}

fn parse_json(body: &str) -> Result<Vec<NewsItem>, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("Некоректний JSON-фід: {e}"))?;
    let arr = v
        .as_array()
        .cloned()
        .or_else(|| v["items"].as_array().cloned())
        .or_else(|| v["news"].as_array().cloned())
        .ok_or("У фіді немає масиву новин")?;
    Ok(arr
        .iter()
        .map(|i| NewsItem {
            title: i["title"].as_str().unwrap_or("Без назви").into(),
            text: i["text"]
                .as_str()
                .or_else(|| i["body"].as_str())
                .or_else(|| i["description"].as_str())
                .unwrap_or("")
                .into(),
            date: i["date"].as_str().or_else(|| i["published"].as_str()).unwrap_or("").into(),
            url: i["url"].as_str().or_else(|| i["link"].as_str()).unwrap_or("").into(),
        })
        .collect())
}

/// Мінімальний RSS-парсер (без XML-крейтів): <item><title/><description/><pubDate/><link/>
fn parse_rss(body: &str) -> Result<Vec<NewsItem>, String> {
    let grab = |item: &str, tag: &str| -> String {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        item.find(&open)
            .and_then(|s| item[s + open.len()..].find(&close).map(|e| item[s + open.len()..s + open.len() + e].to_string()))
            .map(|s| {
                s.replace("<![CDATA[", "")
                    .replace("]]>", "")
                    .replace("&amp;", "&")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for chunk in body.split("<item>").skip(1) {
        let item = &chunk[..chunk.find("</item>").unwrap_or(chunk.len())];
        let title = grab(item, "title");
        if title.is_empty() {
            continue;
        }
        out.push(NewsItem {
            text: grab(item, "description"),
            title,
            date: grab(item, "pubDate"),
            url: grab(item, "link"),
        });
        if out.len() >= 25 {
            break;
        }
    }
    if out.is_empty() {
        return Err("У RSS-фіді не знайдено записів".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_json_accepts_bare_array() {
        let items = parse_json(r#"[{"title":"A","text":"B","date":"2026-01-01","url":"u"}]"#).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "A");
        assert_eq!(items[0].text, "B");
    }

    #[test]
    fn parse_json_accepts_items_and_news_wrappers() {
        let items = parse_json(r#"{"items":[{"title":"T1","body":"X","published":"d1","link":"l1"}]}"#).unwrap();
        assert_eq!(items[0].text, "X");
        assert_eq!(items[0].date, "d1");
        assert_eq!(items[0].url, "l1");
        let items2 = parse_json(r#"{"news":[{"title":"T2","description":"D2"}]}"#).unwrap();
        assert_eq!(items2[0].text, "D2");
    }

    #[test]
    fn parse_json_missing_fields_get_defaults() {
        let items = parse_json(r#"{"items":[{}]}"#).unwrap();
        assert_eq!(items[0].title, "Без назви");
        assert_eq!(items[0].text, "");
    }

    #[test]
    fn parse_json_rejects_garbage_and_empty() {
        assert!(parse_json("not json").is_err());
        assert!(parse_json(r#"{"foo":1}"#).is_err(), "без масиву новин — помилка");
    }

    #[test]
    fn parse_rss_basic() {
        let rss = r#"<rss><channel><item><title>Вихід 1.3</title><description>Що нового</description><pubDate>Thu, 12 Nov 2026</pubDate><link>https://x</link></item></channel></rss>"#;
        let items = parse_rss(rss).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Вихід 1.3");
        assert_eq!(items[0].text, "Що нового");
        assert_eq!(items[0].url, "https://x");
    }

    #[test]
    fn parse_rss_cdata_and_entities() {
        let rss = "<rss><item><title><![CDATA[Мод &amp;FF&lt;X&gt;]]></title><description>&quot;цитата&quot;</description></item></rss>";
        let items = parse_rss(rss).unwrap();
        assert_eq!(items[0].title, "Мод &FF<X>");
        assert_eq!(items[0].text, "\"цитата\"");
    }

    #[test]
    fn parse_rss_skips_items_without_title() {
        let rss = "<rss><item><description>без назви</description></item><item><title>є назва</title></item></rss>";
        let items = parse_rss(rss).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "є назва");
    }

    #[test]
    fn parse_rss_empty_is_error() {
        assert!(parse_rss("<rss><channel></channel></rss>").is_err());
    }

    #[test]
    fn default_feed_is_https() {
        assert!(DEFAULT_FEED.starts_with("https://"));
    }
}
