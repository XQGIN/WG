//! 真实 API 联调检查。
//!
//! 默认被忽略，因为它会向 Wallhaven 发起真实请求。运行方式：
//!
//! ```text
//! cargo test --test live_api -- --ignored --nocapture
//! ```
//!
//! 该测试**不使用任何 API Key**：仅请求 SFW 内容（`purity=100`），
//! 因此不消耗用户配额，也不构成「用 mock 冒充联调」。

// 每个用例先建默认查询再逐项覆写，便于单独验证单个参数
#![allow(clippy::field_reassign_with_default)]

use wallhaven_core::model::bits::{CategorySet, PuritySet};
use wallhaven_core::model::enums::{DownloadMode, Order, Sorting};
use wallhaven_core::model::filters::{RatioFilter, RatioPreset, Resolution, ResolutionFilter};
use wallhaven_core::{build_search_url, SearchQuery};

fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent("wallhaven-downloader-refactor/0.1 (+phase1-verification)")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("client")
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn default_sfw_query_returns_24_items() {
    let query = SearchQuery::default();
    let url = build_search_url(&query, 1).unwrap();
    println!("GET {url}");

    let resp = client().get(&url).send().unwrap();
    assert_eq!(resp.status().as_u16(), 200);

    let body: serde_json::Value = resp.json().unwrap();
    let meta = &body["meta"];
    assert_eq!(meta["per_page"].as_u64(), Some(24), "每页固定 24 条");
    assert_eq!(meta["current_page"].as_u64(), Some(1));
    let data = body["data"].as_array().unwrap();
    assert_eq!(data.len(), 24);

    // 条目必须带 path，且文件名以 wallhaven- 开头
    let path = data[0]["path"].as_str().unwrap();
    let name = path.rsplit('/').next().unwrap();
    assert!(name.starts_with("wallhaven-"), "{name}");
    println!("first item: {name}");
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn category_and_purity_filters_are_honored() {
    let mut query = SearchQuery::default();
    query.mode = DownloadMode::Category;
    query.categories = CategorySet::from_bits(CategorySet::ANIME);
    query.purity = PuritySet::from_bits(PuritySet::SFW);

    let url = build_search_url(&query, 1).unwrap();
    println!("GET {url}");
    let body: serde_json::Value = client().get(&url).send().unwrap().json().unwrap();

    for item in body["data"].as_array().unwrap() {
        assert_eq!(item["category"].as_str(), Some("anime"));
        assert_eq!(item["purity"].as_str(), Some("sfw"));
    }
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn ratio_preset_is_honored() {
    let mut query = SearchQuery::default();
    query.ratios = RatioFilter::from_preset(RatioPreset::Landscape);
    let url = build_search_url(&query, 1).unwrap();
    println!("GET {url}");
    let body: serde_json::Value = client().get(&url).send().unwrap().json().unwrap();

    let items = body["data"].as_array().unwrap();
    assert!(!items.is_empty());
    for item in items {
        let w = item["dimension_x"].as_f64().unwrap();
        let h = item["dimension_y"].as_f64().unwrap();
        let ratio = w / h;
        // 预设含 16x9 / 32x9 / 21x9，均为横向
        assert!(ratio > 1.0, "横向预设不应返回纵向图: {ratio}");
    }
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn order_asc_and_desc_differ() {
    let mut desc = SearchQuery::default();
    desc.sorting = Sorting::DateAdded;
    desc.order = Order::Desc;
    let mut asc = desc.clone();
    asc.order = Order::Asc;

    let desc_body: serde_json::Value = client()
        .get(build_search_url(&desc, 1).unwrap())
        .send()
        .unwrap()
        .json()
        .unwrap();
    let asc_body: serde_json::Value = client()
        .get(build_search_url(&asc, 1).unwrap())
        .send()
        .unwrap()
        .json()
        .unwrap();

    let desc_first = desc_body["data"][0]["id"].as_str().unwrap();
    let asc_first = asc_body["data"][0]["id"].as_str().unwrap();
    println!("desc first={desc_first} asc first={asc_first}");
    assert_ne!(desc_first, asc_first, "order 参数未生效");
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn atleast_filter_is_honored() {
    let mut query = SearchQuery::default();
    query.resolution = ResolutionFilter::at_least(Resolution::parse("3840x2160").unwrap());
    let url = build_search_url(&query, 1).unwrap();
    println!("GET {url}");
    let body: serde_json::Value = client().get(&url).send().unwrap().json().unwrap();

    for item in body["data"].as_array().unwrap() {
        let w = item["dimension_x"].as_u64().unwrap();
        let h = item["dimension_y"].as_u64().unwrap();
        assert!(w >= 3840 && h >= 2160, "atleast 未生效: {w}x{h}");
    }
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn search_mode_keyword_is_honored() {
    let mut query = SearchQuery::default();
    query.mode = DownloadMode::Search;
    query.keyword = Some("landscape".to_string());
    let url = build_search_url(&query, 1).unwrap();
    println!("GET {url}");
    let resp = client().get(&url).send().unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let body: serde_json::Value = resp.json().unwrap();
    assert!(body["meta"]["total"].as_u64().unwrap() > 0);
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn toplist_top_range_changes_result_size() {
    let mut query = SearchQuery::default();
    query.sorting = Sorting::Toplist;

    let day = build_search_url(&query, 1).unwrap();
    query.top_range = Some(wallhaven_core::TopRange::OneYear);
    let year = build_search_url(&query, 1).unwrap();
    println!("day={day}\nyear={year}");

    let day_total = client()
        .get(&day)
        .send()
        .unwrap()
        .json::<serde_json::Value>()
        .unwrap()["meta"]["total"]
        .as_u64()
        .unwrap();
    let year_total = client()
        .get(&year)
        .send()
        .unwrap()
        .json::<serde_json::Value>()
        .unwrap()["meta"]["total"]
        .as_u64()
        .unwrap();
    assert!(
        year_total > day_total,
        "topRange 未生效: {day_total} vs {year_total}"
    );
}

#[test]
#[ignore = "hits the real Wallhaven API; run with --ignored"]
fn random_sorting_returns_seed() {
    let mut query = SearchQuery::default();
    query.sorting = Sorting::Random;
    let url = build_search_url(&query, 1).unwrap();
    println!("GET {url}");
    let body: serde_json::Value = client().get(&url).send().unwrap().json().unwrap();
    let seed = body["meta"]["seed"].as_str();
    println!("seed={seed:?}");
    assert!(seed.is_some(), "random 排序应返回 seed");
    let seed = seed.unwrap();
    assert_eq!(seed.len(), 6);
    assert!(seed.bytes().all(|b| b.is_ascii_alphanumeric()));
}
