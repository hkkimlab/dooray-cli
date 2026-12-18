//! Async Dooray client. Clones share connections and request limits.
//! Dropping a request future cancels it, including pending retry and rate waits.
use reqwest::{Response, Url};
use serde_json::{Value as V, json};
use std::{path::Path, sync::Arc};
use tokio::sync::Mutex;
use tokio::time::{Duration, Instant, sleep};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    General,
    Usage,
    Auth,
    Missing,
    Api,
}
#[derive(Debug)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
    pub api_code: i64,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        general(e.to_string())
    }
}
pub type Result<T> = std::result::Result<T, Error>;
fn error(kind: Kind, message: impl Into<String>) -> Error {
    Error {
        kind,
        message: message.into(),
        api_code: 0,
    }
}
pub fn usage(s: impl Into<String>) -> Error {
    error(Kind::Usage, s)
}
pub fn general(s: impl Into<String>) -> Error {
    error(Kind::General, s)
}
pub fn auth(s: impl Into<String>) -> Error {
    error(Kind::Auth, s)
}
pub fn missing(s: impl Into<String>) -> Error {
    error(Kind::Missing, s)
}
fn api(api_code: i64, s: impl Into<String>) -> Error {
    Error {
        api_code,
        ..error(Kind::Api, s)
    }
}
pub fn text(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn cell(v: &V) -> String {
    match v {
        V::String(s) => s.clone(),
        V::Null => String::new(),
        _ => v.to_string(),
    }
}
pub struct Config {
    pub cache_dir: Option<std::path::PathBuf>,
    token: String,
    pub base_url: String,
    pub file_url: String,
    pub trace: Option<fn(&str)>,
}
impl Config {
    pub fn new(token: impl Into<String>, base: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            cache_dir: None,
            token: token.into(),
            base_url: base.into(),
            file_url: file.into(),
            trace: None,
        }
    }
    pub fn preset(token: impl Into<String>, env: &str) -> Result<Self> {
        let host = match env {
            "" | "gov" => "gov-dooray.com",
            "commercial" => "dooray.com",
            _ => return Err(usage(format!("unknown env: {env}"))),
        };
        Ok(Self::new(
            token,
            format!("https://api.{host}"),
            format!("https://file-api.{host}"),
        ))
    }
}
#[derive(Clone)]
pub struct Client {
    cfg: Arc<Config>,
    http: reqwest::Client,
    bucket: Arc<Mutex<Bucket>>,
    bandwidth: Option<Arc<Bandwidth>>,
    progress: Option<Arc<dyn Fn(u64) + Send + Sync>>,
}

// One payload budget across all file transfers, independent of API rate limits.
struct Bandwidth {
    bytes_per_second: u64,
    next: Mutex<Instant>,
}
impl Bandwidth {
    async fn wait(&self, bytes: usize) {
        let deadline = {
            let mut next = self.next.lock().await;
            *next = (*next).max(Instant::now())
                + Duration::from_secs_f64(bytes as f64 / self.bytes_per_second as f64);
            *next
        };
        tokio::time::sleep_until(deadline).await;
    }
}
impl Client {
    /// Reports the absolute payload offset. Use a separate clone per transfer.
    pub fn with_transfer_progress(mut self, callback: Arc<dyn Fn(u64) + Send + Sync>) -> Self {
        self.progress = Some(callback);
        self
    }
    async fn part(&self, path: &Path) -> Result<reqwest::multipart::Part> {
        use tokio::io::AsyncReadExt;
        let file = tokio::fs::File::open(path).await?;
        let size = file.metadata().await?.len();
        let stream = futures_util::stream::try_unfold(
            (file, self.clone(), 0u64),
            |(mut file, client, offset)| async move {
                let mut buf = vec![0u8; 65536];
                let n = file.read(&mut buf).await?;
                if n == 0 {
                    return Ok::<_, std::io::Error>(None);
                }
                buf.truncate(n);
                if let Some(limit) = &client.bandwidth {
                    limit.wait(n).await;
                }
                let offset = offset + n as u64;
                if let Some(f) = &client.progress {
                    f(offset);
                }
                Ok(Some((buf, (file, client, offset))))
            },
        );
        let part =
            reqwest::multipart::Part::stream_with_length(reqwest::Body::wrap_stream(stream), size)
                .file_name(
                    path.file_name()
                        .ok_or_else(|| usage("file name"))?
                        .to_string_lossy()
                        .into_owned(),
                )
                .mime_str(mime_guess::from_path(path).first_or_octet_stream().as_ref())
                .map_err(|_| usage("file type"))?;
        Ok(part)
    }
}
struct Bucket {
    capacity: f64,
    rate: f64,
    tokens: f64,
    at: Instant,
}
impl Bucket {
    fn refill(&mut self) {
        let now = Instant::now();
        self.tokens = (self.tokens + (now - self.at).as_secs_f64() * self.rate).min(self.capacity);
        self.at = now;
    }
    fn sync(&mut self, r: &Response) {
        let read = |k: &str| {
            r.headers()
                .get(k)?
                .to_str()
                .ok()?
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.)
        };
        self.refill();
        if let Some(n) = read("x-ratelimit-burst-capacity").filter(|n| *n >= 1.) {
            self.capacity = n;
        }
        if let Some(n) = read("x-ratelimit-replenish-rate").filter(|n| *n > 0.) {
            self.rate = n;
        }
        if let Some(n) = read("x-ratelimit-remaining") {
            self.tokens = self.tokens.min(n);
        }
        if r.status() == 429 {
            self.tokens = 0.;
        }
    }
}
fn precision(v: &mut V) {
    match v {
        V::Array(a) => a.iter_mut().for_each(precision),
        V::Object(o) => o.values_mut().for_each(precision),
        V::Number(n) => {
            let s = n.to_string();
            if !s.contains(['.', 'e', 'E'])
                && s.parse::<i64>()
                    .map_or(true, |i| i.unsigned_abs() > 9007199254740991)
            {
                *v = V::String(s)
            }
        }
        _ => (),
    }
}
#[derive(Clone, Copy)]
enum Body<'a> {
    Empty,
    Range(u64),
    Json(&'a V),
    Upload(&'a Path, &'a str, Option<&'a str>),
}
pub fn dooray_host(host: &str) -> bool {
    [
        "dooray.com",
        "gov-dooray.com",
        "dooray.co.kr",
        "gov-dooray.co.kr",
    ]
    .iter()
    .any(|s| host == *s || host.strip_suffix(s).is_some_and(|p| p.ends_with('.')))
}
fn url(base: &str, path: &str, q: &V) -> Result<Url> {
    let mut u = Url::parse(&format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    ))
    .map_err(|_| general("invalid API URL"))?;
    if let Some(map) = q.as_object() {
        for (k, v) in map {
            let s = match v {
                V::Null => continue,
                V::Array(a) if a.is_empty() => continue,
                V::Array(a) => a.iter().map(cell).collect::<Vec<_>>().join(","),
                _ => cell(v),
            };
            u.query_pairs_mut().append_pair(k, &s);
        }
    }
    Ok(u)
}
impl Client {
    pub fn new(cfg: Config) -> Result<Self> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| general("HTTP client initialization failed"))?;
        Ok(Self {
            cfg: Arc::new(cfg),
            http,
            bandwidth: None,
            progress: None,
            bucket: Arc::new(Mutex::new(Bucket {
                capacity: 20.,
                rate: 5.,
                tokens: 20.,
                at: Instant::now(),
            })),
        })
    }
    /// Limit aggregate upload and download payload bytes per second. Zero disables pacing.
    /// Clones made after this call share the same budget.
    pub fn with_transfer_limit(mut self, bytes_per_second: u64) -> Self {
        self.bandwidth = (bytes_per_second > 0).then(|| {
            Arc::new(Bandwidth {
                bytes_per_second,
                next: Mutex::new(Instant::now()),
            })
        });
        self
    }
    async fn acquire(&self) {
        loop {
            let mut b = self.bucket.lock().await;
            b.refill();
            if b.tokens >= 1. {
                b.tokens -= 1.;
                return;
            }
            let wait = ((1. - b.tokens) / b.rate).clamp(0.01, 60.);
            drop(b);
            sleep(Duration::from_secs_f64(wait)).await
        }
    }
    fn trusted(&self, u: &Url, secure: bool) -> bool {
        if u.scheme() != "https" && secure {
            return false;
        }
        (u.scheme() == "https" && dooray_host(u.host_str().unwrap_or_default()))
            || [&self.cfg.base_url, &self.cfg.file_url]
                .iter()
                .any(|s| Url::parse(s).is_ok_and(|base| base.origin() == u.origin()))
    }
    async fn exchange(
        &self,
        mut method: &str,
        mut u: Url,
        mut body: Body<'_>,
        raw: bool,
    ) -> Result<Response> {
        let mut secure = false;
        for _ in 0..=5 {
            secure |= u.scheme() == "https";
            let idempotent = !matches!(body, Body::Upload(..))
                && matches!(method, "GET" | "PUT" | "DELETE" | "HEAD");
            for attempt in 0..3 {
                self.acquire().await;
                let mut req = self.http.request(
                    method.parse().map_err(|_| usage("invalid method"))?,
                    u.clone(),
                );
                if self.trusted(&u, secure) {
                    req = req.header("Authorization", format!("dooray-api {}", self.cfg.token))
                }
                if !raw {
                    req = req.timeout(Duration::from_secs(120))
                }
                req = match body {
                    Body::Empty => req,
                    Body::Range(offset) => req
                        .header("Range", format!("bytes={offset}-"))
                        .header("Accept-Encoding", "identity"),
                    Body::Json(v) => req.json(v),
                    Body::Upload(p, key, kind) => {
                        let mut form = reqwest::multipart::Form::new();
                        if let Some(t) = kind {
                            form = form.text("type", t.to_owned())
                        }
                        let form = if self.bandwidth.is_some() || self.progress.is_some() {
                            form.part(key.to_owned(), self.part(p).await?)
                        } else {
                            form.file(key.to_owned(), p).await?
                        };
                        req.multipart(form)
                    }
                };
                if let Some(trace) = self.cfg.trace {
                    trace(&format!(
                        "{method} {}{}",
                        u.origin().ascii_serialization(),
                        u.path()
                    ))
                }
                let mut delay = (1 << attempt) as f64;
                match req.send().await {
                    Err(_) if !idempotent || attempt == 2 => {
                        return Err(api(0, "network: request failed"));
                    }
                    Err(_) => (),
                    Ok(r) => {
                        self.bucket.lock().await.sync(&r);
                        let st = r.status().as_u16();
                        if let Some(trace) = self.cfg.trace {
                            trace(&format!("<- {st}"))
                        }
                        if st == 429 {
                            if attempt == 2 {
                                return Err(api(429, "rate limited"));
                            }
                            if let Some(n) = r
                                .headers()
                                .get("retry-after")
                                .and_then(|s| s.to_str().ok()?.parse::<f64>().ok())
                                .filter(|n| n.is_finite() && *n > 0.)
                            {
                                delay = n.min(60.)
                            }
                        } else if (300..400).contains(&st)
                            && let Some(location) = r.headers().get("location")
                        {
                            u = u
                                .join(location.to_str().map_err(|_| general("invalid redirect"))?)
                                .map_err(|_| general("invalid redirect"))?;
                            if !matches!(st, 307 | 308) {
                                method = "GET";
                                if !matches!(body, Body::Range(_)) {
                                    body = Body::Empty;
                                }
                            }
                            break;
                        } else if st < 500 || !idempotent || attempt == 2 {
                            return Ok(r);
                        }
                    }
                }
                sleep(Duration::from_secs_f64(delay)).await;
            }
        }
        Err(general("too many redirects"))
    }
    async fn decode(&self, r: Response) -> Result<V> {
        let status = r.status().as_u16();
        let bytes = r
            .bytes()
            .await
            .map_err(|_| api(0, "network: incomplete response"))?;
        let mut v: V = serde_json::from_slice(&bytes).unwrap_or_default();
        precision(&mut v);
        let h = &v["header"];
        let code = h["resultCode"].as_i64();
        let msg = |fallback: String| {
            let m = text(&h["resultMessage"]);
            if m.is_empty() {
                fallback
            } else if self.cfg.token.is_empty() {
                m.replace('+', " ")
            } else {
                m.replace(&self.cfg.token, "[redacted]").replace('+', " ")
            }
        };
        match status {
            401 | 403 => Err(auth(msg(format!("unauthorized ({status})")))),
            404 => Err(missing(msg("not found".into()))),
            500.. => Err(api(status.into(), msg(format!("server error {status}")))),
            400.. => Err(api(
                code.unwrap_or(status.into()),
                msg(format!("http error {status}")),
            )),
            _ if !v.is_object() => Err(general("decode envelope: invalid or empty body")),
            _ if h["isSuccessful"] != true || code.unwrap_or(0) != 0 => Err(api(
                code.unwrap_or(0),
                msg(format!("api error {}", code.unwrap_or(0))),
            )),
            _ => Ok(v),
        }
    }
    async fn envelope(&self, m: &str, p: &str, q: V, b: V) -> Result<V> {
        let body = if b.is_null() {
            Body::Empty
        } else {
            Body::Json(&b)
        };
        self.decode(
            self.exchange(m, url(&self.cfg.base_url, p, &q)?, body, false)
                .await?,
        )
        .await
    }
    pub async fn call(&self, m: &str, p: &str, q: V, b: V) -> Result<V> {
        Ok(self.envelope(m, p, q, b).await?["result"].take())
    }
    pub async fn get(&self, p: &str, q: V) -> Result<V> {
        self.call("GET", p, q, V::Null).await
    }
}
#[derive(Default)]
pub struct Changes<'a> {
    pub since: Option<&'a str>,
    pub file_id: Option<&'a str>,
    pub size: Option<u32>,
}
impl Client {
    /// Fetch exactly one page. Cursor selection belongs to the caller.
    pub async fn changes(&self, drive: &str, q: Changes<'_>) -> Result<Vec<V>> {
        let rows = self
            .get(
                &format!("/drive/v2/drives/{drive}/changes"),
                json!({"latestRevision":q.since,"fileId":q.file_id,"size":q.size}),
            )
            .await?;
        match rows {
            V::Array(a) => Ok(a),
            _ => Err(general("invalid changes response")),
        }
    }
}
#[derive(Default)]
pub struct Args {
    pub name: String,
    pub values: Vec<String>,
    pub options: std::collections::HashMap<String, Vec<String>>,
}
impl Args {
    pub fn opt(&self, k: &str) -> Option<&str> {
        self.options.get(k)?.last().map(String::as_str)
    }
    pub fn s(&self, k: &str) -> &str {
        self.opt(k).unwrap_or_default()
    }
    pub fn has(&self, k: &str) -> bool {
        self.opt(k).is_some()
    }
    pub fn arg(&self, i: usize) -> &str {
        self.values.get(i).map(String::as_str).unwrap_or_default()
    }
}
impl Client {
    pub async fn list(&self, p: &str, q: V, limit: usize) -> Result<Vec<V>> {
        self.pages(p, q, limit, false).await
    }
    pub async fn complete_list(&self, p: &str, q: V) -> Result<Vec<V>> {
        self.pages(p, q, 0, true).await
    }
    async fn pages(&self, p: &str, mut q: V, limit: usize, strict: bool) -> Result<Vec<V>> {
        let mut all = vec![];
        let mut first = std::collections::HashSet::new();
        let mut total = None;
        if q["size"].as_u64().unwrap_or_default() == 0 {
            q["size"] = json!(100)
        }
        for page in 0u64.. {
            q["page"] = json!(page);
            let mut env = self.envelope("GET", p, q.clone(), V::Null).await?;
            let current = env["totalCount"].as_u64();
            if strict && total.is_some() && current != total {
                return Err(general("inconsistent listing"));
            }
            total = current.or(total);
            let batch = match env["result"].take() {
                V::Array(a) => a,
                V::Null if !strict => vec![],
                _ => return Err(general("invalid listing")),
            };
            if batch.is_empty() {
                if strict && total.is_some_and(|n| n != all.len() as u64) {
                    return Err(general("incomplete listing"));
                }
                break;
            }
            if !first.insert(batch[0].to_string()) {
                if strict {
                    return Err(general("repeated page in listing"));
                }
                break;
            }
            all.extend(batch);
            if limit > 0 && all.len() >= limit {
                all.truncate(limit);
                break;
            }
            if total.is_some_and(|n| all.len() as u64 >= n) {
                if strict && total != Some(all.len() as u64) {
                    return Err(general("inconsistent listing"));
                }
                break;
            }
        }
        Ok(all)
    }
    pub async fn upload(
        &self,
        m: &str,
        path: &str,
        q: V,
        file: &Path,
        file_host: bool,
    ) -> Result<V> {
        let base = if file_host {
            &self.cfg.file_url
        } else {
            &self.cfg.base_url
        };
        let r = self
            .exchange(
                m,
                url(base, path, &q)?,
                Body::Upload(file, "file", None),
                true,
            )
            .await?;
        Ok(self.decode(r).await?["result"].take())
    }
    pub async fn download(&self, path: &str, q: V, dest: &Path, file_host: bool) -> Result<()> {
        let base = if file_host {
            &self.cfg.file_url
        } else {
            &self.cfg.base_url
        };
        let r = self
            .exchange("GET", url(base, path, &q)?, Body::Empty, true)
            .await?;
        self.save_stream(r, dest).await
    }
    async fn save_stream(&self, r: Response, dest: &Path) -> Result<()> {
        match r.status().as_u16() {
            200..=299 => (),
            404 => return Err(missing("file not found")),
            n @ (401 | 403) => return Err(auth(format!("download unauthorized ({n})"))),
            n => return Err(api(n.into(), format!("download failed {n}"))),
        }
        let dir = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        tokio::fs::create_dir_all(dir).await?;
        let (file, tmp) = tempfile::NamedTempFile::new_in(dir)?.into_parts();

        self.write_stream(r, file, 0, None).await?;
        tmp.persist(dest).map_err(|e| e.error)?;
        Ok(())
    }
    async fn write_stream(
        &self,
        mut r: Response,
        file: std::fs::File,
        mut offset: u64,
        total: Option<u64>,
    ) -> Result<()> {
        use tokio::io::AsyncWriteExt;
        let mut output = tokio::fs::File::from_std(file);
        if let Some(f) = &self.progress {
            f(offset);
        }

        while let Some(chunk) = r
            .chunk()
            .await
            .map_err(|_| api(0, "network: incomplete download"))?
        {
            if let Some(limit) = &self.bandwidth {
                limit.wait(chunk.len()).await;
            }
            offset = offset
                .checked_add(chunk.len() as u64)
                .ok_or_else(|| general("invalid size"))?;
            if total.is_some_and(|t| offset > t) {
                return Err(general("oversized response"));
            }
            output.write_all(&chunk).await?;
            if let Some(f) = &self.progress {
                f(offset);
            }
        }
        output.flush().await?;
        if total.is_some_and(|t| t != offset) {
            return Err(api(0, "network: incomplete download"));
        }

        Ok(())
    }
}
pub fn id(s: &str) -> bool {
    s.len() >= 15 && s.bytes().all(|b| b.is_ascii_digit())
}
pub fn find(items: &[V], want: &str, kind: &str, key: &str) -> Result<V> {
    let mut hits: Vec<_> = items.iter().filter(|v| v[key] == want).collect();
    if hits.is_empty() {
        hits = items
            .iter()
            .filter(|v| text(&v[key]).to_lowercase().contains(&want.to_lowercase()))
            .collect()
    }
    let describe = |v: &V| format!("  - {} ({})", cell(&v[key]), cell(&v["id"]));
    match hits.as_slice() {
        [v] => Ok((*v).clone()),
        [] => {
            let samples = if items.is_empty() {
                String::new()
            } else {
                format!(
                    "\ncandidates:\n{}",
                    items
                        .iter()
                        .take(5)
                        .map(describe)
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            };
            Err(missing(format!("no {kind} matches '{want}'{samples}")))
        }
        _ => Err(usage(format!(
            "{} {kind}s match '{want}'; use the id or a more specific name:\n{}",
            hits.len(),
            hits.into_iter()
                .map(describe)
                .collect::<Vec<_>>()
                .join("\n")
        ))),
    }
}
pub fn defined(mut v: V) -> V {
    if let Some(m) = v.as_object_mut() {
        m.retain(|_, v| !v.is_null())
    }
    v
}
pub fn safe_name(s: &str) -> Result<&str> {
    if matches!(s, "" | "." | "..") || s.contains(['/', '\\', '\0', ':']) || s.ends_with(['.', ' '])
    {
        return Err(general(format!("unsafe file name from server: {s:?}")));
    }
    Ok(s)
}
pub mod drive;
impl Args {
    pub fn limit(&self) -> usize {
        self.s("limit").parse().unwrap_or_default()
    }
    pub fn many(&self, k: &str) -> Vec<&str> {
        self.options
            .get(k)
            .into_iter()
            .flatten()
            .flat_map(|s| s.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect()
    }
}
impl Client {
    pub async fn me(&self) -> Result<V> {
        self.get("/common/v1/members/me", V::Null).await
    }
}
pub fn array(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn first<'a>(vs: &[&'a V]) -> &'a V {
    vs.iter()
        .copied()
        .find(|v| !v.is_null())
        .unwrap_or(&V::Null)
}
impl Args {
    pub fn choice(&self, k: &str, allowed: &str) -> Result<Option<&str>> {
        let value = self.opt(k);
        if value.is_some_and(|s| !allowed.split('|').any(|v| v == s)) {
            return Err(usage(format!("--{k} must be one of {allowed}")));
        }
        Ok(value)
    }
    pub fn number(&self, k: &str, default: usize) -> Result<usize> {
        match self.opt(k) {
            Some(v) => v
                .parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| usage(format!("--{k} must be a positive integer"))),
            None => Ok(default),
        }
    }
}
impl Client {
    pub async fn member(&self, who: &str) -> Result<String> {
        if id(who) {
            return Ok(who.to_owned());
        }
        if who.eq_ignore_ascii_case("me") {
            return Ok(cell(&self.me().await?["id"]));
        }
        let (key, query) = if who.contains('@') {
            ("externalEmailAddress", "externalEmailAddresses")
        } else {
            ("name", "name")
        };
        let v = self
            .list("/common/v1/members", json!({query:who}), 0)
            .await?;
        Ok(cell(&find(&v, who, "member", key)?["id"]))
    }
    pub async fn members(&self, people: &[&str]) -> Result<Vec<V>> {
        let mut out = vec![];
        for p in people {
            out.push(
                json!({"type":"member","member":{"organizationMemberId":self.member(p).await?}}),
            )
        }
        Ok(out)
    }
    pub async fn write(&self, m: &str, path: &str, body: V) -> Result<V> {
        self.call(m, path, V::Null, body).await
    }
}
#[cfg(feature = "services")]
mod misc;
#[cfg(feature = "services")]
mod project;
#[cfg(feature = "services")]
pub mod schedule;
#[cfg(feature = "services")]
pub fn joined(v: &V, key: &str) -> String {
    array(v)
        .iter()
        .map(|r| cell(&r[key]))
        .collect::<Vec<_>>()
        .join(", ")
}
#[cfg(feature = "services")]
pub fn url_parts(input: &str) -> Vec<String> {
    let Ok(u) = Url::parse(input) else {
        return vec![];
    };
    if !matches!(u.scheme(), "http" | "https") || !dooray_host(u.host_str().unwrap_or_default()) {
        return vec![];
    }
    u.path()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
#[cfg(feature = "services")]
pub mod post;
#[cfg(feature = "services")]
pub type Editor = fn(&str, bool) -> Result<String>;
#[cfg(feature = "services")]
pub fn replace(a: &Args, content: &str) -> Result<(String, usize, String)> {
    let old = a.s("old");
    let new = a.s("new");
    if old.is_empty() || old == new {
        return Err(usage("empty or unchanged --old"));
    }
    let hits = content
        .as_bytes()
        .windows(old.len())
        .filter(|w| *w == old.as_bytes())
        .count();
    if hits == 0 {
        return Err(usage(
            "--old was not found in the body (exact match, whitespace included)",
        ));
    }
    if hits > 1 && !a.has("all") {
        return Err(usage(format!(
            "--old matches {hits} places; pass --all, or add surrounding text to make it unique"
        )));
    }
    let mut preview = vec![];
    let mut count = 0;
    for (i, _) in content.match_indices(old) {
        let end = i + old.len();
        let start = content[..i].rfind('\n').map_or(0, |x| x + 1);
        let stop = content[end..].find('\n').map_or(content.len(), |x| x + end);
        let after = format!("{}{}{}", &content[start..i], new, &content[end..stop]);
        preview.extend(content[start..stop].split('\n').map(|l| format!("-{l}")));
        preview.extend(after.split('\n').map(|l| format!("+{l}")));
        count += 1;
    }
    Ok((content.replace(old, new), count, preview.join("\n")))
}
#[cfg(feature = "services")]
mod wiki;
#[cfg(feature = "services")]
impl Client {
    async fn multipart(&self, path: &str, local: &str, key: &str, kind: Option<&str>) -> Result<V> {
        let r = self
            .exchange(
                "POST",
                url(&self.cfg.base_url, path, &V::Null)?,
                Body::Upload(Path::new(local), key, kind),
                true,
            )
            .await?;
        Ok(self.decode(r).await?["result"].take())
    }
    async fn attachments(&self, a: &Args, base: &str, wiki: Option<&str>) -> Result<V> {
        let path = format!("{base}/files");
        let y = a.arg(1);
        let file = format!("{path}/{y}");
        let op = a.name.split_whitespace().last().unwrap_or_default();
        let list = async || -> Result<Vec<V>> {
            if wiki.is_none() {
                return self.list(&path, V::Null, 0).await;
            }
            let page = self.get(base, V::Null).await?;
            let mut all = vec![];
            for (k, kind) in [("files", "general"), ("images", "inline_image")] {
                for v in array(&page[k]) {
                    let mut row = v.clone();
                    if row["type"].is_null() {
                        row["type"] = json!(kind)
                    }
                    all.push(row)
                }
            }
            Ok(all)
        };
        let raw = if wiki.is_some() {
            V::Null
        } else {
            json!({"media":"raw"})
        };
        match op {
            "list" => Ok(V::Array(list().await?)),
            "delete" => self.write("DELETE", &file, V::Null).await,
            "upload" => {
                if let Some(w) = wiki {
                    let v = self
                        .multipart(&path, y, "file", a.choice("type", "general|inline_image")?)
                        .await?;
                    Ok(json!([v, w]))
                } else {
                    Ok(
                        json!({"id":self.upload("POST",&path,V::Null,Path::new(y),false).await?["id"]}),
                    )
                }
            }
            "download" => {
                let dest = if a.has("output") {
                    a.s("output").to_owned()
                } else {
                    let name = if wiki.is_some() {
                        list()
                            .await?
                            .iter()
                            .find(|v| v["id"] == y)
                            .map(|v| cell(&v["name"]))
                            .unwrap_or_else(|| y.into())
                    } else {
                        cell(&self.get(&file, json!({"media":"meta"})).await?["name"])
                    };
                    safe_name(&name)?.to_owned()
                };
                self.download(&file, raw, Path::new(&dest), false).await?;
                Ok(json!({"fileId":y,"path":dest}))
            }
            "download-all" => {
                let dir = Path::new(a.s("output"));
                std::fs::create_dir_all(dir)?;
                let mut saved = vec![];
                for v in list().await? {
                    let id = text(&v["id"]);
                    let name = safe_name(text(&v["name"]))?;
                    let dest = if dir == Path::new(".") {
                        Path::new(name).to_owned()
                    } else {
                        dir.join(name)
                    };
                    self.download(&format!("{path}/{id}"), raw.clone(), &dest, false)
                        .await?;
                    saved.push(json!({"fileId":id,"path":dest}))
                }
                Ok(V::Array(saved))
            }
            _ => Err(usage("invalid attachment operation")),
        }
    }
}

#[cfg(feature = "services")]
pub mod mail;
#[cfg(feature = "services")]
mod messenger;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_scope_rechecked_even_on_configured_downgrade() {
        let c = Client::new(Config::new(
            "synthetic",
            "https://api.example.org",
            "http://files.example.org",
        ))
        .unwrap();
        for (u, secure, expected) in [
            ("https://api.example.org/download", true, true),
            ("https://file-api.gov-dooray.com/x", true, true),
            ("https://evil-dooray.com/x", true, false),
            ("https://dooray.com.other.example/x", true, false),
            ("http://file-api.gov-dooray.com/x", true, false),
            ("http://files.example.org/x", true, false),
            ("http://files.example.org/x", false, true),
        ] {
            assert_eq!(c.trusted(&Url::parse(u).unwrap(), secure), expected);
        }
    }
}
