//! Модуль пожертв: інтеграція з банкою Monobank та онлайн-лідербордом.
//! Лідерборд запитується лише тоді, коли вкладка «Пожертви» відкрита на фронтенді.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Базовий URL банки Monobank. Замініть на власне посилання виду
/// `https://send.monobank.ua/jar/XXXXXXXXXX`.
pub const DEFAULT_MONOBANK_JAR_URL: &str = "https://send.monobank.ua/jar/6i37v8Tp61";
pub const MIN_DONATION_UAH: u32 = 10;
pub const MAX_DONATION_UAH: u32 = 29_999;

const TIMEOUT_SECS: u64 = 6;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LeaderboardEntry {
    pub rank: u32,
    pub name: String,
    pub amount_uah: f64,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub badge: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RecentDonation {
    pub name: String,
    pub amount_uah: f64,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub created_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DonationsState {
    pub jar_url: String,
    pub jar_title: String,
    pub collected_uah: f64,
    pub goal_uah: f64,
    pub top_all_time: Vec<LeaderboardEntry>,
    pub top_month: Vec<LeaderboardEntry>,
    pub recent: Vec<RecentDonation>,
    pub updated_at: u64,
    pub online: bool,
}

fn base_url() -> String {
    let cfg = crate::config::load();
    let u = cfg.online_url.trim();
    if u.is_empty() {
        "https://voxeler.app/api".to_string()
    } else {
        u.trim_end_matches('/').to_string()
    }
}

/// Перевіряє, що посилання веде саме на банку Monobank (`https://send.monobank.ua/jar/...`),
/// і формує URL з параметрами суми (`a`) та коментаря/ніка (`t`).
pub fn build_monobank_pay_url(
    jar_url: &str,
    amount_uah: Option<u32>,
    comment: Option<&str>,
) -> Result<String, String> {
    let base = jar_url.trim();
    if base.is_empty() {
        return Err("Посилання на банку Monobank ще не налаштовано".into());
    }
    let parsed = reqwest::Url::parse(base).map_err(|e| format!("Некоректний URL банки: {e}"))?;
    if parsed.scheme() != "https" || parsed.host_str() != Some("send.monobank.ua") {
        return Err("Дозволено лише посилання https://send.monobank.ua/jar/...".into());
    }
    if !parsed.path().starts_with("/jar/") || parsed.path().len() <= "/jar/".len() {
        return Err("URL має вказувати на конкретну банку (/jar/...)".into());
    }

    if let Some(a) = amount_uah {
        if !(MIN_DONATION_UAH..=MAX_DONATION_UAH).contains(&a) {
            return Err(format!(
                "Сума пожертви має бути від {MIN_DONATION_UAH} до {MAX_DONATION_UAH} ₴"
            ));
        }
    }

    let mut out = parsed;
    {
        let mut pairs = out.query_pairs_mut();
        if let Some(a) = amount_uah {
            pairs.append_pair("a", &a.to_string());
        }
        if let Some(c) = comment.map(str::trim).filter(|s| !s.is_empty()) {
            let trimmed: String = c.chars().take(24).collect();
            pairs.append_pair("t", &trimmed);
        }
    }
    Ok(out.to_string())
}

fn parse_entries(val: &Value) -> Vec<LeaderboardEntry> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let name = item["name"].as_str()?.trim();
            if name.is_empty() {
                return None;
            }
            let amount_uah = item["amount_uah"].as_f64().unwrap_or(0.0).max(0.0);
            let rank = item["rank"].as_u64().map(|r| r as u32).unwrap_or((i + 1) as u32);
            Some(LeaderboardEntry {
                rank,
                name: name.to_string(),
                amount_uah,
                message: item["message"].as_str().unwrap_or("").to_string(),
                badge: item["badge"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect()
}

fn parse_recent(val: &Value) -> Vec<RecentDonation> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item["name"].as_str()?.trim();
            if name.is_empty() {
                return None;
            }
            Some(RecentDonation {
                name: name.to_string(),
                amount_uah: item["amount_uah"].as_f64().unwrap_or(0.0).max(0.0),
                message: item["message"].as_str().unwrap_or("").to_string(),
                created_at: item["created_at"].as_u64().unwrap_or(0),
            })
        })
        .collect()
}

pub fn parse_leaderboard_json(v: &Value, default_jar_url: &str) -> DonationsState {
    let api_jar = v["jar_url"].as_str().unwrap_or("").trim();
    let jar_url = if !default_jar_url.trim().is_empty() {
        default_jar_url.trim().to_string()
    } else {
        api_jar.to_string()
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    DonationsState {
        jar_url,
        jar_title: v["jar_title"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Підтримка Voxel Launcher")
            .to_string(),
        collected_uah: v["collected_uah"].as_f64().unwrap_or(0.0).max(0.0),
        goal_uah: v["goal_uah"].as_f64().unwrap_or(0.0).max(0.0),
        top_all_time: parse_entries(&v["top_all_time"]),
        top_month: parse_entries(&v["top_month"]),
        recent: parse_recent(&v["recent"]),
        updated_at: v["updated_at"].as_u64().unwrap_or(now),
        online: true,
    }
}

/// Завантажує актуальний стан лідербордів з сервера.
/// Якщо сервер недоступний — повертає офлайн-стан без паніки.
pub fn fetch_leaderboard() -> DonationsState {
    let url = format!("{}/donations/leaderboard", base_url());
    let Ok(resp) = crate::downloader::client()
        .get(&url)
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
        .header("Accept", "application/json")
        .send()
    else {
        return offline_state();
    };
    if !resp.status().is_success() {
        return offline_state();
    }
    match resp.json::<Value>() {
        Ok(v) => parse_leaderboard_json(&v, DEFAULT_MONOBANK_JAR_URL),
        Err(_) => offline_state(),
    }
}

fn offline_state() -> DonationsState {
    DonationsState {
        jar_url: DEFAULT_MONOBANK_JAR_URL.to_string(),
        jar_title: "Підтримка Voxel Launcher".to_string(),
        collected_uah: 0.0,
        goal_uah: 0.0,
        top_all_time: Vec::new(),
        top_month: Vec::new(),
        recent: Vec::new(),
        updated_at: 0,
        online: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_url_rejects_non_monobank_hosts() {
        assert!(build_monobank_pay_url("https://evil.com/jar/abc", Some(100), None).is_err());
        assert!(build_monobank_pay_url("http://send.monobank.ua/jar/abc", Some(100), None).is_err());
        assert!(build_monobank_pay_url("https://send.monobank.ua/other/abc", Some(100), None).is_err());
        assert!(build_monobank_pay_url("", Some(100), None).is_err());
    }

    #[test]
    fn build_url_appends_amount_and_comment() {
        let url = build_monobank_pay_url(
            "https://send.monobank.ua/jar/3xTestJar",
            Some(250),
            Some("Steve_UA"),
        )
        .unwrap();
        assert!(url.starts_with("https://send.monobank.ua/jar/3xTestJar?"));
        assert!(url.contains("a=250"));
        assert!(url.contains("t=Steve_UA"));
    }

    #[test]
    fn build_url_enforces_amount_limits() {
        let jar = "https://send.monobank.ua/jar/3xTestJar";
        assert!(build_monobank_pay_url(jar, Some(9), None).is_err());
        assert!(build_monobank_pay_url(jar, Some(0), None).is_err());
        assert!(build_monobank_pay_url(jar, Some(30_000), None).is_err());
        assert!(build_monobank_pay_url(jar, Some(10), None).is_ok());
        assert!(build_monobank_pay_url(jar, Some(29_999), None).is_ok());
    }

    #[test]
    fn parse_leaderboard_handles_valid_payload() {
        let payload = json!({
            "jar_url": "https://send.monobank.ua/jar/abc123",
            "jar_title": "На сервери",
            "collected_uah": 1500.5,
            "goal_uah": 5000.0,
            "top_all_time": [
                { "name": "Alex", "amount_uah": 1000, "message": "GG" }
            ],
            "top_month": [],
            "recent": [
                { "name": "Alex", "amount_uah": 1000, "created_at": 1700000000 }
            ]
        });
        let st = parse_leaderboard_json(&payload, "");
        assert!(st.online);
        assert_eq!(st.jar_url, "https://send.monobank.ua/jar/abc123");
        assert_eq!(st.top_all_time.len(), 1);
        assert_eq!(st.top_all_time[0].rank, 1);
        assert_eq!(st.top_all_time[0].name, "Alex");
        assert_eq!(st.recent.len(), 1);
    }

    #[test]
    fn parse_leaderboard_matches_relay_server_contract() {
        let payload = json!({
            "jar_url": "https://send.monobank.ua/jar/6i37v8Tp61",
            "jar_title": "Підтримка Voxel Launcher",
            "collected_uah": 1500,
            "goal_uah": 5000,
            "top_all_time": [
                { "rank": 1, "name": "Steve_UA", "amount_uah": 1000, "message": "", "badge": "" }
            ],
            "top_month": [
                { "rank": 1, "name": "Steve_UA", "amount_uah": 250, "message": "", "badge": "" }
            ],
            "recent": [
                { "name": "Steve_UA", "amount_uah": 250, "message": "", "created_at": 1765465200 }
            ],
            "updated_at": 1765465201
        });
        let st = parse_leaderboard_json(&payload, DEFAULT_MONOBANK_JAR_URL);
        assert!(st.online);
        assert_eq!(st.jar_url, DEFAULT_MONOBANK_JAR_URL);
        assert_eq!(st.collected_uah, 1500.0);
        assert_eq!(st.goal_uah, 5000.0);
        assert_eq!(st.top_all_time[0].rank, 1);
        assert_eq!(st.top_month[0].amount_uah, 250.0);
        assert_eq!(st.recent[0].created_at, 1765465200);
        assert_eq!(st.updated_at, 1765465201);
    }
}
