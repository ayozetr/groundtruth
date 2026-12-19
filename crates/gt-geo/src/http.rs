//! HTTP with an on-disk cache. Every download is keyed by its URL (and body, for POSTs) so a second
//! build of the same area works offline and doesn't load the public services again.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A service's answer, short enough for an error message: an HTML page's title (or its text
/// without the tags), on one line, at most 160 characters.
fn gist(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(&body[..body.len().min(64 * 1024)]);
    let lower = text.to_ascii_lowercase();
    let title = lower
        .find("<title>")
        .and_then(|a| lower[a..].find("</title>").map(|b| &text[a + 7..a + b]));
    let plain: String = match title {
        Some(t) if !t.trim().is_empty() => t.to_string(),
        _ => {
            let mut out = String::new();
            let mut tag = false;
            for c in text.chars() {
                match c {
                    '<' => tag = true,
                    '>' if tag => {
                        tag = false;
                        out.push(' ');
                    }
                    _ if !tag => out.push(c),
                    _ => {}
                }
            }
            out
        }
    };
    let one: String = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 160 {
        format!("{}…", one.chars().take(160).collect::<String>())
    } else {
        one
    }
}

/// Identifies the tool to the public services, as their usage policies ask. No personal data.
pub const USER_AGENT: &str = concat!(
    "groundtruth/",
    env!("CARGO_PKG_VERSION"),
    " (open-source AC track generator)"
);

/// Responses can be large (a Copernicus tile is 5-30 MB, an Overpass answer for a big area more).
const BODY_LIMIT: u64 = 512 * 1024 * 1024;

pub struct Client {
    agent: ureq::Agent,
    cache: PathBuf,
}

/// What a GET found: a body, or a definite "no such resource" (a missing DEM tile over the sea).
pub enum Fetched {
    Body(Vec<u8>),
    Missing,
}

impl Client {
    pub fn new(cache: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&cache).with_context(|| format!("creating cache {}", cache.display()))?;
        let agent = ureq::Agent::config_builder()
            .user_agent(USER_AGENT)
            .timeout_global(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .build()
            .into();
        Ok(Self { agent, cache })
    }

    /// `$XDG_CACHE_HOME/groundtruth`, else `~/.cache/groundtruth`, else `%LOCALAPPDATA%\groundtruth`.
    pub fn default_cache_dir() -> PathBuf {
        if let Some(d) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(d).join("groundtruth");
        }
        if let Some(d) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(d).join("groundtruth");
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".cache").join("groundtruth")
    }

    fn cache_path(&self, kind: &str, key: &str) -> PathBuf {
        self.cache.join(kind).join(format!("{:016x}", fnv1a(key.as_bytes())))
    }

    /// GET with cache. A response `missing(status, body)` accepts is a definite "no such resource"
    /// (a DEM tile over the sea, an area outside a service's coverage): it's cached as such, as an
    /// empty marker file. A 200 body must pass `valid` before it's cached (services answer errors
    /// with 200 too). Anything else is an error and isn't cached. A busy or unreachable server
    /// (429, 500, 502, 503, 504, or no answer) is asked again, after 1, 2 and 4 s.
    pub fn get(
        &self,
        kind: &str,
        url: &str,
        missing: impl Fn(u16, &[u8]) -> bool,
        valid: impl Fn(&[u8]) -> bool,
    ) -> Result<Fetched> {
        let path = self.cache_path(kind, url);
        let marker = path.with_extension("missing");
        if marker.exists() {
            return Ok(Fetched::Missing);
        }
        if let Ok(b) = std::fs::read(&path) {
            return Ok(Fetched::Body(b));
        }
        let mut wait = Duration::from_secs(1);
        let (status, body) = loop {
            let answer = self
                .agent
                .get(url)
                .call()
                .map_err(anyhow::Error::from)
                .and_then(|mut resp| {
                    let status = resp.status().as_u16();
                    let body = resp.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;
                    Ok((status, body))
                });
            let busy = match &answer {
                Ok((status, _)) => TRANSIENT.contains(status),
                Err(_) => true,
            };
            if !busy || wait > Duration::from_secs(4) {
                break answer.with_context(|| format!("GET {url}"))?;
            }
            std::thread::sleep(wait);
            wait *= 2;
        };
        if status != 200 {
            if missing(status, &body) {
                write_atomic(&marker, b"")?;
                return Ok(Fetched::Missing);
            }
            anyhow::bail!("GET {url}: HTTP {status}: {}", gist(&body));
        }
        if !valid(&body) {
            anyhow::bail!("GET {url}: unexpected answer: {}", gist(&body));
        }
        write_atomic(&path, &body)?;
        Ok(Fetched::Body(body))
    }

    /// The size of the file at `url` (a HEAD request's Content-Length), cached.
    pub fn content_length(&self, kind: &str, url: &str) -> Result<u64> {
        let path = self.cache_path(kind, &format!("{url}#length"));
        if let Some(n) = std::fs::read_to_string(&path).ok().and_then(|t| t.trim().parse().ok()) {
            return Ok(n);
        }
        let resp = self.agent.head(url).call().with_context(|| format!("HEAD {url}"))?;
        anyhow::ensure!(
            resp.status().as_u16() == 200,
            "HEAD {url}: HTTP {}",
            resp.status().as_u16()
        );
        let n: u64 = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .with_context(|| format!("HEAD {url}: no Content-Length"))?;
        write_atomic(&path, n.to_string().as_bytes())?;
        Ok(n)
    }

    /// Bytes `start..start + len` of `url` (an HTTP range request), cached per range. The answer
    /// must be exactly that long (a short read at the end of the file is an error: callers ask for
    /// ranges inside the file).
    pub fn get_range(&self, kind: &str, url: &str, start: u64, len: u64) -> Result<Vec<u8>> {
        let path = self.cache_path(kind, &format!("{url}#{start}+{len}"));
        if let Ok(b) = std::fs::read(&path) {
            if b.len() as u64 == len {
                return Ok(b);
            }
            // A cut-short file from an older version: fetch it again.
            let _ = std::fs::remove_file(&path);
        }
        let mut resp = self
            .agent
            .get(url)
            .header("Range", format!("bytes={start}-{}", start + len - 1))
            .call()
            .with_context(|| format!("GET {url} range {start}+{len}"))?;
        let status = resp.status().as_u16();
        anyhow::ensure!(
            status == 206,
            "GET {url} range {start}+{len}: HTTP {status} (range requests unsupported?)"
        );
        let body = resp.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;
        anyhow::ensure!(
            body.len() as u64 == len,
            "GET {url} range {start}+{len}: got {} bytes",
            body.len()
        );
        write_atomic(&path, &body)?;
        Ok(body)
    }

    /// POST a form to the first of `urls` that answers 200 with a body `reject` accepts (returns None
    /// for), retrying the set with exponential backoff while they're busy (429, 502, 503, 504, or a
    /// rejected body). Cached by the form body.
    pub fn post_form(
        &self,
        kind: &str,
        urls: &[&str],
        form: &[(&str, &str)],
        reject: impl Fn(&[u8]) -> Option<String>,
    ) -> Result<Vec<u8>> {
        let key: String = form.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        let path = self.cache_path(kind, &key);
        if let Ok(b) = std::fs::read(&path) {
            return Ok(b);
        }
        let mut wait = Duration::from_secs(2);
        let mut last = String::new();
        for _round in 0..6 {
            for url in urls {
                match self.agent.post(*url).send_form(form.iter().copied()) {
                    Ok(mut resp) => {
                        let status = resp.status().as_u16();
                        if status == 200 {
                            let body = resp.body_mut().with_config().limit(BODY_LIMIT).read_to_vec()?;
                            // A busy server can answer 200 with an error page: never cache that.
                            match reject(&body) {
                                None => {
                                    write_atomic(&path, &body)?;
                                    return Ok(body);
                                }
                                Some(why) => {
                                    last = format!("{url}: {why}");
                                    continue;
                                }
                            }
                        }
                        let text = resp.body_mut().read_to_vec().unwrap_or_default();
                        last = format!("{url}: HTTP {status}: {}", gist(&text));
                        if ![429, 502, 503, 504].contains(&status) {
                            anyhow::bail!("{last}");
                        }
                    }
                    Err(e) => last = format!("{url}: {e}"),
                }
            }
            std::thread::sleep(wait);
            wait *= 2;
        }
        anyhow::bail!("every server failed; last error: {last}")
    }
}

/// Answers that say "try again later".
const TRANSIENT: [u16; 5] = [429, 500, 502, 503, 504];

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Unique per writer: two threads fetching the same thing mustn't share a temporary file.
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{n}.part", std::process::id()));
    std::fs::write(&tmp, data).with_context(|| format!("writing {}", tmp.display()))?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        // Another thread got the same answer there first (where renaming onto it is refused).
        if path.is_file() {
            return Ok(());
        }
        return Err(e).with_context(|| format!("writing {}", path.display()));
    }
    Ok(())
}

/// FNV-1a: a stable cache key that doesn't need another dependency. Collisions don't matter at this scale.
pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server on localhost answering each request with the next of `answers` (status, body).
    fn serve(answers: Vec<(u16, &'static str)>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let Ok((mut s, _)) = listener.accept() else { return };
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://{addr}/tile")
    }

    #[test]
    fn a_busy_server_is_asked_again_and_only_the_good_answer_is_kept() {
        let dir = std::env::temp_dir().join(format!("gt-http-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let client = Client::new(dir.clone()).unwrap();
        let url = serve(vec![(503, "<title>busy</title>"), (200, "tile")]);
        match client.get("t", &url, |_, _| false, |_| true).unwrap() {
            Fetched::Body(b) => assert_eq!(b, b"tile"),
            Fetched::Missing => panic!("missing"),
        }
        // A definite refusal isn't asked again.
        let url = serve(vec![(403, "<title>Forbidden</title>"), (200, "late")]);
        let err = client.get("t", &url, |_, _| false, |_| true).err().unwrap();
        assert!(format!("{err:#}").contains("HTTP 403: Forbidden"), "{err:#}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn error_pages_are_cut_to_their_gist() {
        let page = b"<!DOCTYPE html>\n<html><head><title>504 Gateway Time-out</title></head>\n<body><h1>504</h1></body></html>";
        assert_eq!(gist(page), "504 Gateway Time-out");
        assert_eq!(gist(b"<p>rate\n  limited</p>"), "rate limited");
        assert_eq!(gist(b"plain text"), "plain text");
        assert!(gist("x ".repeat(400).as_bytes()).chars().count() <= 161);
    }
}
