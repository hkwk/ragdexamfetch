use std::{collections::HashSet, env, fs, path::Path};

use anyhow::{Context, Result};
use clap::Parser;
use dotenv::dotenv;
use reqwest::blocking::Client;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};

/// Command line arguments.
#[derive(Parser)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// clear seen history before running
    #[arg(long)]
    reset: bool,
}

/// data we scrape from the site.
#[derive(Debug, Serialize, Deserialize)]
struct Item {
    text: String,
    link: String,
    date: String,
}

const JS_URL: &str = "https://img.wanwang.xin/pubsf/31125/31125370/\
cdn-static-pages/pages/pc/26582_zh-cn.html.Body.js\
?version=20260224133107";
const REFERER: &str = "https://www.ragd.org.cn/kstz";
const SEEN_FILE: &str = "seen.json";

fn load_seen(path: &Path) -> Result<HashSet<String>> {
    if !path.exists() {
        return Ok(HashSet::new());
    }
    let data = fs::read_to_string(path)
        .with_context(|| format!("failed to read seen file {:?}", path))?;
    let vec: Vec<String> = serde_json::from_str(&data)
        .with_context(|| "seen file contained invalid JSON" )?;
    Ok(vec.into_iter().collect())
}

fn save_seen(path: &Path, seen: &HashSet<String>) -> Result<()> {
    let vec: Vec<&String> = seen.iter().collect();
    let data = serde_json::to_string_pretty(&vec)?;
    fs::write(path, data).with_context(|| format!("failed to write seen file {:?}", path))
}

/// Decode a JavaScript string literal.
fn decode_js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                match n {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '\'' => out.push('\''),
                    '"' => out.push('"'),
                    'u' => {
                        let mut hex = String::new();
                        for _ in 0..4 {
                            if let Some(h) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u16::from_str_radix(&hex, 16) {
                            if let Some(ch) = std::char::from_u32(code as u32) {
                                out.push(ch);
                            }
                        }
                    }
                    'x' => {
                        let mut hex = String::new();
                        for _ in 0..2 {
                            if let Some(h) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u8::from_str_radix(&hex, 16) {
                            out.push(code as char);
                        }
                    }
                    other => out.push(other),
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// convert a latin1-encoded string back to utf8 if necessary
fn fix_encoding(s: &str) -> String {
    let bytes: Vec<u8> = s.chars().map(|c| c as u8).collect();
    if let Ok(decoded) = String::from_utf8(bytes) {
        decoded
    } else {
        s.to_string()
    }
}

fn fetch_items(client: &Client) -> Result<Vec<Item>> {
    let resp = client
        .get(JS_URL)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .header("Referer", REFERER)
        .timeout(std::time::Duration::from_secs(15))
        .send()?
        .error_for_status()?;

    let js_text = resp.text()?;

    // some versions of the site return a small javascript file that simply
    // calls ``document.write('...')`` with the real html; others now deliver
    // the html directly.  We support both.  If the extraction fails we fall
    // back to using the entire response as the payload and log a message so
    // it's easier to notice when the format changes again.
    let payload: String;
    if let Some(after) = js_text.split("document.write('").nth(1) {
        if let Some(before) = after.split("');").next() {
            payload = before.to_string();
        } else {
            payload = String::new();
        }
    } else if let Some(after) = js_text.split("document.write(\"").nth(1) {
        if let Some(before) = after.split("\");").next() {
            payload = before.to_string();
        } else {
            payload = String::new();
        }
    } else {
        // no wrapper detected
        eprintln!("warning: document.write wrapper not found, using entire response as payload");
        payload = js_text.clone();
    }

    if payload.is_empty() {
        // nothing to parse
        return Ok(Vec::new());
    }

    // unescape the Javascript string if it was quoted; this will also decode
    // standalone \uXXXX sequences in the raw response.
    let mut decoded = decode_js_string(&payload);
    decoded = fix_encoding(&decoded);
    decoded = decoded.replace("\\u003c", "<").replace("\\u003e", ">");

    let document = Html::parse_document(&decoded);
    let item_sel = Selector::parse("div.w-list-inner.f-clearfix").unwrap();
    let link_sel = Selector::parse("a.w-list-link").unwrap();
    let found = document.select(&item_sel).count();
    println!("found {} candidate item divs", found);

    let mut items = Vec::new();

    for div in document.select(&item_sel) {
        if let Some(a) = div.select(&link_sel).next() {
            let text = a.text().collect::<String>().trim().to_string();
            let mut link = a.value().attr("href").unwrap_or("").to_string();
            if link.starts_with('/') {
                link = format!("https://www.ragd.org.cn{}", link);
            }
            // find previous sibling span.w-list-date
            let mut date = String::new();
            let mut sib = div.prev_sibling();
            while let Some(node) = sib {
                if let Some(elem) = node.value().as_element() {
                    if elem.name() == "span" {
                        if elem.attr("class").map_or(false, |c| c.contains("w-list-date")) {
                            if let Some(elem_ref) = scraper::ElementRef::wrap(node) {
                                date = elem_ref.text().collect::<String>().trim().to_string();
                            }
                            break;
                        }
                    }
                }
                sib = node.prev_sibling();
            }
            items.push(Item { text, link, date });
        }
    }

    Ok(items)
}

fn send_dingtalk_message(client: &Client, url: &str, content: &str) -> Result<serde_json::Value> {
    let mut body = serde_json::Map::new();
    body.insert("msgtype".into(), serde_json::Value::String("text".into()));
    let mut text = serde_json::Map::new();
    text.insert("content".into(), serde_json::Value::String(content.into()));
    body.insert("text".into(), serde_json::Value::Object(text));
    let resp = client
        .post(url)
        .header("Content-Type", "application/json;charset=utf-8")
        .json(&body)
        .timeout(std::time::Duration::from_secs(10))
        .send()?
        .error_for_status()?;
    let value = resp.json()?;
    Ok(value)
}

fn main() -> Result<()> {
    dotenv().ok();
    let args = Args::parse();

    let access_token = env::var("ACCESS_TOKEN").or_else(|_| env::var("access_token"))
        .context("ACCESS_TOKEN not found in environment. Please add it to .env with key ACCESS_TOKEN")?;
    let dingtalk_url = format!("https://oapi.dingtalk.com/robot/send?access_token={}", access_token);

    if args.reset && Path::new(SEEN_FILE).exists() {
        fs::remove_file(SEEN_FILE).ok();
        println!("Cleared seen history");
    }

    let mut seen = load_seen(Path::new(SEEN_FILE))?;
    println!("Loaded {} seen items.", seen.len());

    match fetch_items(&Client::new()) {
        Ok(items) => {
            for itm in items {
                if !seen.contains(&itm.text) {
                    seen.insert(itm.text.clone());
                    let msg_body = format!("{} {} {}", itm.date, itm.text, itm.link);
                    let msg = format!("广东无线电考试消息推送：{}", msg_body);
                    println!("Sending message: {}", msg);
                    match send_dingtalk_message(&Client::new(), &dingtalk_url, &msg) {
                        Ok(resp) => println!("DingTalk response: {:?}", resp),
                        Err(e) => eprintln!("Failed to send message: {}", e),
                    }
                    // save immediately
                    if let Err(e) = save_seen(Path::new(SEEN_FILE), &seen) {
                        eprintln!("Failed to save seen file: {}", e);
                    }
                }
            }
        }
        Err(e) => eprintln!("Error during fetch/push: {}", e),
    }

    Ok(())
}
