use super::*;
use futures_util::{StreamExt, stream};
use schedule::{instant, parse};
use std::collections::{BTreeMap, HashMap, HashSet};
const M: &str = "/messenger/v1/channels";
fn ids(v: &V) -> impl Iterator<Item = &str> {
    array(&v["users"]["participants"])
        .iter()
        .filter_map(|p| p["member"]["organizationMemberId"].as_str())
}
impl Client {
    async fn channel_id(&self, s: &str) -> Result<String> {
        if id(s) {
            return Ok(s.into());
        }
        let mut channels = self.cached_list("channels", M, V::Null, 1).await?;
        channels.retain(|r| !text(&r["title"]).is_empty());
        Ok(cell(&find(&channels, s, "channel", "title")?["id"]))
    }
    async fn names(&self, ids: Vec<String>, seconds: Option<u64>) -> HashMap<String, String> {
        let mut names = HashMap::new();
        let mut missing = vec![];
        for id in ids {
            if names.contains_key(&id) {
                continue;
            }
            let cached = self
                .cached(&format!("member-names/{id}"), 24)
                .unwrap_or_default();
            if cached.is_null() {
                missing.push(id.clone())
            }
            names.insert(id, cell(&cached));
        }
        if seconds == Some(0) {
            return names;
        }
        let mut requests = stream::iter(missing)
            .map(|id| async move {
                let m = self
                    .get(&format!("/common/v1/members/{id}"), V::Null)
                    .await
                    .unwrap_or_default();
                (id, cell(&m["name"]))
            })
            .buffer_unordered(8);
        let run = async {
            while let Some((id, name)) = requests.next().await {
                if !name.is_empty() {
                    if id.bytes().all(|b| b.is_ascii_digit()) {
                        let _ = self.store(&format!("member-names/{id}"), &json!(name));
                    }
                    names.insert(id, name);
                }
            }
        };
        if let Some(n) = seconds {
            let _ = tokio::time::timeout(Duration::from_secs(n), run).await;
        } else {
            run.await
        }
        names
    }
    async fn channels(&self, a: &Args, progress: impl Fn(String)) -> Result<V> {
        let kind = a.choice("type", "direct|private|me|bot")?;
        let budget = a
            .opt("name-budget")
            .unwrap_or("30")
            .parse::<u64>()
            .map_err(|_| usage("--name-budget must be a whole number of seconds, 0 or more"))?;
        let mut rows = self.list(M, V::Null, 0).await?;
        rows.retain(|v| {
            (a.has("all") || v["status"] == "normal" && v["displayed"] != false)
                && kind.is_none_or(|s| v["type"] == s)
                && text(&v["title"])
                    .to_lowercase()
                    .contains(&a.s("search").to_lowercase())
        });
        rows.sort_by_key(|v| std::cmp::Reverse(instant(&v["updatedAt"])));
        if a.limit() > 0 {
            rows.truncate(a.limit())
        }
        let mut order: Vec<_> = rows.iter().collect();
        order.sort_by_key(|v| !text(&v["title"]).trim().is_empty());
        let names = self
            .names(
                order.into_iter().flat_map(ids).map(String::from).collect(),
                Some(budget),
            )
            .await;
        let missing = names.values().filter(|s| s.is_empty()).count();
        if missing > 0 {
            progress(format!(
                "names: {missing} members have no name (lookup failed or --name-budget {budget}s ran out; found names are cached)"
            ))
        }
        for r in &mut rows {
            r["participants"] = V::Array(
                ids(r)
                    .map(|id| json!({"organizationMemberId":id,"name":names[id]}))
                    .collect(),
            );
            if let Some(mid) = r["me"]["member"]["organizationMemberId"].as_str() {
                r["meId"] = json!(mid)
            }
        }
        Ok(V::Array(rows))
    }
    async fn logs(&self, a: &Args, progress: impl Fn(String)) -> Result<V> {
        let since = a
            .opt("since")
            .map(parse)
            .transpose()?
            .map(|v| v.timestamp_millis());
        let until = a
            .opt("until")
            .map(|s| {
                parse(s).map(|v| v.timestamp_millis() + if s.len() == 10 { 86399999 } else { 0 })
            })
            .transpose()?;
        if since.zip(until).is_some_and(|(s, u)| s > u) {
            return Err(usage("--since must not be after --until"));
        }
        let tally = a.has("count-only");
        let ranged = since.is_some() || until.is_some();
        if a.has("count") && (a.has("all") || tally) {
            return Err(usage(format!(
                "-n/--count cannot be combined with {}",
                if a.has("all") {
                    "--all"
                } else {
                    "--count-only"
                }
            )));
        }
        let count = a.number(
            "count",
            if a.has("all") || ranged {
                usize::MAX
            } else {
                20
            },
        )?;
        let ch = self.channel_id(a.arg(0)).await?;
        let path = format!("{M}/{ch}/logs");
        if tally && !a.has("all") && !ranged {
            let v = self.get(&path, json!({"size":1})).await?;
            return Ok(defined(
                json!({"channelId":ch,"latestSeq":v[0]["seq"],"approximate":true}),
            ));
        }
        let mut all = vec![];
        let mut seen = HashSet::new();
        let mut asked = HashSet::new();
        let mut cursor = None;
        let mut latest = V::Null;
        loop {
            let size = if until.is_some() {
                1000
            } else {
                1000.min(count - all.len())
            };
            let env = self
                .envelope("GET", &path, json!({"size":size,"logId":cursor}), V::Null)
                .await?;
            let page = array(&env["result"]);
            if latest.is_null() {
                latest = env["result"][0]["seq"].clone()
            }
            for row in page {
                if seen.insert(cell(&row["id"])) && all.len() < count {
                    let t = instant(&row["sentAt"]);
                    if since.is_none_or(|s| t >= s) && until.is_none_or(|u| t <= u) {
                        all.push(row.clone())
                    }
                }
            }
            let Some(last) = page.last() else { break };
            if cursor.is_some() {
                progress(format!(
                    "logs: {} messages, oldest {}",
                    seen.len(),
                    cell(&last["sentAt"])
                ))
            }
            if env["hasMore"] != true
                || all.len() >= count
                || since.is_some_and(|s| instant(&last["sentAt"]) < s)
                || !asked.insert(cell(&last["id"]))
            {
                break;
            }
            cursor = Some(cell(&last["id"]));
        }
        all.reverse();
        if tally {
            let mut counts = BTreeMap::new();
            for r in &all {
                *counts
                    .entry(r["type"].as_str().unwrap_or("UNKNOWN"))
                    .or_insert(0usize) += 1;
            }
            return Ok(defined(
                json!({"channelId":ch,"latestSeq":latest,"count":all.len(),"byType":counts,"oldest":all.first().map(|r|&r["sentAt"]),"newest":all.last().map(|r|&r["sentAt"])}),
            ));
        }
        let names = self
            .names(
                all.iter()
                    .map(|r| &r["sender"]["member"])
                    .filter(|m| text(&m["name"]).is_empty())
                    .filter_map(|m| m["organizationMemberId"].as_str().map(String::from))
                    .collect(),
                None,
            )
            .await;
        for row in &mut all {
            let m = &row["sender"]["member"];
            if text(&m["name"]).is_empty()
                && let Some(name) = names.get(text(&m["organizationMemberId"]))
            {
                let mut member = m.clone();
                member["name"] = json!(name);
                row["sender"] = json!({"member":member})
            }
        }
        Ok(V::Array(all))
    }
    pub async fn messenger(&self, a: &Args, hooks: &V, progress: impl Fn(String)) -> Result<V> {
        let cmd = a.name.as_str();
        let x = a.arg(0);
        let y = a.arg(1);
        let message = |i| a.opt("message").unwrap_or(a.arg(i));
        if cmd == "messenger channel list" {
            return self.channels(a, progress).await;
        }
        if cmd == "messenger logs" {
            return self.logs(a, progress).await;
        }
        if cmd == "messenger send" {
            if ["to", "channel", "hook"]
                .iter()
                .filter(|k| a.has(k))
                .count()
                != 1
            {
                return Err(usage("pass exactly one of --to, --channel or --hook"));
            }
            let body = message(0);
            if body.is_empty() {
                return Err(usage(
                    "message text is empty (pass it as an argument or use --stdin)",
                ));
            }
            if let Some(h) = a.opt("hook") {
                let u = hooks[h].as_str().ok_or_else(|| {
                    usage(format!(
                        "no hook named '{h}' in config.yaml (hooks: {})",
                        hooks
                            .as_object()
                            .filter(|m| !m.is_empty())
                            .map(|m| m.keys().cloned().collect::<Vec<_>>().join(", "))
                            .unwrap_or_else(|| "none".into())
                    ))
                })?;
                let st = self
                    .http
                    .post(u)
                    .json(&json!({"botName":a.s("bot-name"),"text":body}))
                    .send()
                    .await
                    .map_err(|_| api(0, "network: hook request failed"))?
                    .status();
                if !st.is_success() {
                    return Err(api(
                        st.as_u16().into(),
                        format!("hook send failed {}", st.as_u16()),
                    ));
                }
                return Ok(V::Null);
            }
            if let Some(channel) = a.opt("channel") {
                return self
                    .write(
                        "POST",
                        &format!("{M}/{}/logs", self.channel_id(channel).await?),
                        json!({"text":body}),
                    )
                    .await;
            }
            return self
                .write(
                    "POST",
                    &format!("{M}/direct-send"),
                    json!({"text":body,"organizationMemberId":self.member(a.s("to")).await?}),
                )
                .await;
        }
        if cmd.starts_with("messenger channel") {
            let create = cmd.ends_with("create");
            let ch = if create {
                String::new()
            } else {
                self.channel_id(x).await?
            };
            let kind = a.choice("type", "private|direct")?;
            let mut who = a.many("member");
            if who.is_empty() {
                who.push("me")
            }
            let mut mids = vec![];
            for w in who {
                mids.push(self.member(w).await?)
            }
            if create {
                let r=self.call("POST",M,json!({"idType":"member-id"}),json!({"type":kind,"title":a.s("title"),"memberIds":mids,"capacity":a.s("capacity")})).await?;
                if let Some(p) = self.cache_path("channels")
                    && p.try_exists()?
                {
                    std::fs::remove_file(p)?
                }
                return Ok(json!({"id":r["id"]}));
            }
            let op = if cmd.ends_with("join") {
                "join"
            } else {
                "leave"
            };
            return self
                .write(
                    "POST",
                    &format!("{M}/{ch}/members/{op}"),
                    json!({"memberIds":mids}),
                )
                .await;
        }
        if a.has("log") && a.has("thread-text") {
            return Err(usage("--thread-text only applies without --log"));
        }
        let body = message(if cmd == "messenger thread" { 1 } else { 2 });
        if body.is_empty()
            && matches!(
                cmd,
                "messenger thread" | "messenger reply" | "messenger edit"
            )
        {
            return Err(usage("message text is empty"));
        }
        let ch = self.channel_id(x).await?;
        let base = format!("{M}/{ch}");
        let log = format!("{base}/logs/{y}");
        match cmd {
            "messenger delete" => self.write("DELETE", &log, V::Null).await,
            "messenger edit" => self.write("PUT", &log, json!({"text":body})).await,
            "messenger reply" => {
                self.write("POST", &format!("{log}/reply"), json!({"text":body}))
                    .await
            }
            "messenger thread" => {
                let path = a
                    .opt("log")
                    .map(|l| format!("{base}/logs/{l}"))
                    .unwrap_or(base);
                self.write(
                    "POST",
                    &format!("{path}/threads/create-and-send"),
                    defined(json!({"text":body,"threadText":a.opt("thread-text")})),
                )
                .await
            }
            "messenger upload" => {
                let r = self
                    .multipart(&format!("{base}/files"), y, "attach", None)
                    .await?;
                Ok(json!({"fileId":r["id"],"logId":r["log"]["id"]}))
            }
            "messenger download" => {
                let u = url(
                    &self.cfg.base_url,
                    &format!("{base}/files/{y}"),
                    &json!({"media":"raw"}),
                )?;
                let r = self.exchange("GET", u, Body::Empty, true).await?;
                let header = r
                    .headers()
                    .get("content-disposition")
                    .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
                    .unwrap_or_default();
                let name = header
                    .split(';')
                    .find_map(|s| {
                        s.trim()
                            .split_once('=')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("filename"))
                            .map(|(_, s)| s.trim_matches('"'))
                    })
                    .unwrap_or(y);
                let dest = if a.has("output") {
                    a.s("output")
                } else {
                    safe_name(name)?
                }
                .to_owned();
                Self::save_stream(r, Path::new(&dest)).await?;
                Ok(json!({"fileId":y,"path":dest}))
            }
            _ => Err(usage("invalid messenger action")),
        }
    }
}
