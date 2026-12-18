use super::*;
use std::{fs, path::PathBuf};
const P: &str = "/project/v1/projects";
impl Client {
    pub(crate) fn cache_path(&self, key: &str) -> Option<PathBuf> {
        if !key.split('/').all(|k| {
            !k.is_empty()
                && k != "."
                && k != ".."
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        }) {
            return None;
        }
        Some(self.cfg.cache_dir.as_ref()?.join(format!("{key}.json")))
    }
    pub(crate) fn cached(&self, key: &str, hours: i64) -> Option<V> {
        let v: V = serde_json::from_slice(&fs::read(self.cache_path(key)?).ok()?).ok()?;
        let age = chrono::Utc::now()
            .timestamp_millis()
            .checked_sub(v["savedAt"].as_i64()?)?;
        (age >= 0 && age <= hours * 3600000).then(|| v["data"].clone())
    }
    pub(crate) fn store(&self, key: &str, v: &V) -> Result<()> {
        if let Some(p) = self.cache_path(key) {
            let dir = p.parent().unwrap();
            fs::create_dir_all(dir)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(
                tmp.as_file(),
                &json!({"savedAt":chrono::Utc::now().timestamp_millis(),"data":v}),
            )
            .map_err(|_| general("write cache"))?;
            tmp.persist(p).map_err(|e| e.error)?;
        }
        Ok(())
    }
    pub(crate) async fn cached_list(
        &self,
        key: &str,
        path: &str,
        q: V,
        hours: i64,
    ) -> Result<Vec<V>> {
        if let Some(V::Array(v)) = self.cached(key, hours) {
            return Ok(v);
        }
        let v = self.list(path, q, 0).await?;
        self.store(key, &json!(v))?;
        Ok(v)
    }
    pub async fn project_id(&self, want: &str) -> Result<String> {
        if id(want) {
            return Ok(want.into());
        }
        let mut rows = self
            .cached_list("projects", P, json!({"member":"me"}), 1)
            .await?;
        if !rows.iter().any(|v| {
            text(&v["code"])
                .to_lowercase()
                .contains(&want.to_lowercase())
        }) {
            rows.extend(
                self.cached_list(
                    "projects-private",
                    P,
                    json!({"member":"me","type":"private"}),
                    1,
                )
                .await?,
            )
        }
        Ok(cell(&find(&rows, want, "project", "code")?["id"]))
    }
    pub(crate) async fn lookup(&self, pid: &str, kind: &str, want: &str) -> Result<V> {
        if id(want) && kind != "workflow" {
            return Ok(json!({"id":want}));
        }
        let mut rows = self
            .cached_list(
                &format!("{kind}s/{pid}"),
                &format!("{P}/{pid}/{kind}s"),
                V::Null,
                24,
            )
            .await?;
        let key = match kind {
            "workflow" => {
                if let Some(w) = rows.iter().find(|w| w["id"] == want).or_else(|| {
                    rows.iter()
                        .filter(|w| w["class"] == want)
                        .min_by_key(|w| w["order"].as_i64().unwrap_or(0))
                }) {
                    return Ok(w.clone());
                }
                "name"
            }
            "member-group" => {
                rows = flatten(rows);
                "code"
            }
            "template" => "templateName",
            "tag" => {
                for t in &mut rows {
                    if !text(&t["tagGroup"]["name"]).is_empty() {
                        t["full"] = json!(format!(
                            "{}:{}",
                            text(&t["tagGroup"]["name"]),
                            text(&t["name"])
                        ))
                    } else {
                        t["full"] = t["name"].clone()
                    }
                }
                let exact: Vec<_> = rows.iter().filter(|r| r["full"] == want).collect();
                if exact.len() == 1 {
                    return Ok(exact[0].clone());
                }
                if want.contains(':') { "full" } else { "name" }
            }
            _ => "name",
        };
        find(&rows, want, kind, key)
    }
    pub(crate) async fn lookup_id(&self, pid: &str, kind: &str, want: &str) -> Result<String> {
        Ok(cell(&self.lookup(pid, kind, want).await?["id"]))
    }
    pub async fn project(&self, a: &Args) -> Result<V> {
        let cmd = a.name.as_str();
        let x = a.arg(0);
        let create = cmd.ends_with(" create");
        match cmd {
            "project list" => {
                let mut rows=self.list(P,json!({"member":"me","type":a.opt("type"),"scope":a.opt("scope"),"state":a.opt("state")}),if a.has("search"){0}else{a.limit()}).await?;
                let search = a.s("search").to_lowercase();
                rows.retain(|v| text(&v["code"]).to_lowercase().contains(&search));
                if a.limit() > 0 {
                    rows.truncate(a.limit())
                }
                Ok(V::Array(rows))
            }
            "project categories" => self.get("/project/v1/project-categories", V::Null).await,
            "project is-creatable" => {
                let reason = match self
                    .write("POST", &format!("{P}/is-creatable"), json!({"code":x}))
                    .await
                {
                    Ok(_) => String::new(),
                    Err(e) if e.kind == Kind::Api => e.message,
                    Err(e) => return Err(e),
                };
                Ok(json!({"code":x,"creatable":reason.is_empty(),"reason":reason}))
            }
            "project get" | "project archive" | "project activate" => {
                let path = format!("{P}/{}", self.project_id(x).await?);
                if cmd == "project get" {
                    return self.get(&path, V::Null).await;
                }
                let state = if cmd == "project archive" {
                    "archive"
                } else {
                    "active"
                };
                self.write("POST", &format!("{path}/set-{state}"), V::Null)
                    .await
            }
            "project create" | "project update" => {
                let body = defined(
                    json!({"code":a.opt("code"),"description":a.opt("description"),"scope":a.choice("scope","private|public")?,"projectCategoryId":a.opt("category")}),
                );
                if create {
                    return Ok(
                        json!({"id":self.write("POST",P,body).await?["id"],"code":a.s("code")}),
                    );
                }
                if body == json!({}) {
                    return Err(usage(
                        "nothing to update: pass --code, --description or --category",
                    ));
                }
                self.write("PUT", &format!("{P}/{}", self.project_id(x).await?), body)
                    .await
            }
            _ => self.project_child(a).await,
        }
    }
    async fn project_child(&self, a: &Args) -> Result<V> {
        let x = a.arg(0);
        let pid = self.project_id(a.s("project")).await?;
        let mut words = a.name.split_whitespace().skip(1);
        let kind = words.next().unwrap_or_default();
        let op = words.next().unwrap_or_default();
        let path = if kind == "email" {
            format!("{P}/{pid}/email-addresses")
        } else {
            format!("{P}/{pid}/{kind}s")
        };
        if op == "list" {
            let v = self
                .list(
                    &path,
                    V::Null,
                    if matches!(kind, "member-group" | "workflow") {
                        0
                    } else {
                        a.limit()
                    },
                )
                .await?;
            return Ok(V::Array(if kind == "member-group" {
                flatten(v)
            } else {
                v
            }));
        }
        if op == "add" {
            a.choice("role", "member|admin")?;
        }
        let target = match (kind, op) {
            ("member", _) => self.member(x).await?,
            ("tag" | "template" | "member-group", "get" | "delete" | "update") => {
                self.lookup_id(&pid, kind, x).await?
            }
            _ => x.to_owned(),
        };
        let dest = format!("{path}/{target}");
        if op == "get" {
            return self.get(&dest,json!({"interpolation":(kind=="template").then_some(!a.has("no-interpolation"))})).await;
        }
        let mut result = V::Null;
        match (kind, op) {
            ("member", "add") => {
                result =
                    json!({"organizationMemberId":target,"role":a.choice("role","member|admin")?});
                self.write("POST", &path, result.clone()).await?;
            }
            ("member", "remove") | ("milestone" | "template", "delete") => {
                self.write("DELETE", &dest, V::Null).await?;
            }
            ("workflow", "delete") => {
                let wf = self.lookup(&pid, kind, x).await?;
                let to = self.lookup(&pid, kind, a.s("move-to")).await?;
                self.write(
                    "POST",
                    &format!("{path}/{}/delete", text(&wf["id"])),
                    json!({"toBeWorkflowId":to["id"]}),
                )
                .await?;
                result = json!({"name":wf["name"],"to":to["name"]})
            }
            ("tag", "group") => {
                let flag = |k: &str| {
                    if a.has(k) {
                        Some(true)
                    } else if a.has(&format!("no-{k}")) {
                        Some(false)
                    } else {
                        None
                    }
                };
                let b =
                    defined(json!({"mandatory":flag("mandatory"),"selectOne":flag("select-one")}));
                if b == json!({}) {
                    return Err(usage(
                        "pass --mandatory/--no-mandatory and/or --select-one/--no-select-one",
                    ));
                }
                let rows = self.list(&path, V::Null, 0).await?;
                let g = rows
                    .iter()
                    .map(|t| &t["tagGroup"])
                    .find(|g| g["id"] == x || g["name"] == x)
                    .ok_or_else(|| usage(format!("no tag group '{x}' in this project")))?;
                self.write(
                    "PUT",
                    &format!("{P}/{pid}/tag-groups/{}", text(&g["id"])),
                    b,
                )
                .await?;
                result = g.clone()
            }
            _ => {
                let mut dest = dest;
                let body = match kind {
                    "milestone" => {
                        let day = |k: &str| {
                            a.opt(k)
                                .map(|v| {
                                    schedule::parse(v).map(|t| {
                                        format!(
                                            "{}+09:00",
                                            t.with_timezone(&schedule::kst()).date_naive()
                                        )
                                    })
                                })
                                .transpose()
                        };
                        defined(
                            json!({"name":a.opt("name"),"status":a.choice("status","open|closed")?,"startedAt":day("started-at")?,"endedAt":day("ended-at")?}),
                        )
                    }
                    "workflow" => {
                        let mut b = defined(
                            json!({"name":a.opt("name"),"class":a.choice("class","backlog|registered|working|closed")?,"order":a.opt("order").map(str::parse::<i64>).transpose().map_err(|_|usage("invalid order"))?}),
                        );
                        if op == "update" {
                            let w = self.lookup(&pid, kind, x).await?;
                            dest = format!("{path}/{}", text(&w["id"]));
                            for k in ["name", "class", "order"] {
                                if b[k].is_null() && !w[k].is_null() {
                                    b[k] = w[k].clone()
                                }
                            }
                            result = w
                        }
                        b
                    }
                    "tag" => defined(json!({"name":a.s("name"),"color":a.opt("color")})),
                    "template" => {
                        if let Some(s) = a.opt("body-json") {
                            let data = if let Some(f) = s.strip_prefix('@') {
                                fs::read_to_string(f)?
                            } else {
                                s.to_owned()
                            };
                            serde_json::from_str(&data).map_err(|e:serde_json::Error|{
 let detail=e.to_string();
 if detail.starts_with("key must be a string")||detail.starts_with("EOF while parsing an object"){
 let index=data.split_inclusive('\n').take(e.line()-1).map(str::len).sum::<usize>()+e.column().saturating_sub(1);
 usage(format!("--body-json: Expected property name or '}}' in JSON at position {index} (line {} column {})",e.line(),e.column()))
 }else{usage(format!("--body-json: {e}"))}
 })?
                        } else {
                            if !a.has("name") {
                                return Err(usage("pass --body-json, or at least --name"));
                            }
                            defined(
                                json!({"templateName":a.s("name"),"subject":a.opt("subject"),"body":a.opt("body").map(|s|json!({"mimeType":"text/x-markdown","content":s}))}),
                            )
                        }
                    }
                    "hook" | "wiki-hook" => {
                        if !a.has("event") {
                            return Err(usage("pass at least one --event"));
                        }
                        if kind == "hook" {
                            defined(
                                json!({"url":a.s("url"),"type":a.choice("type","task|project")?,"sendEvents":a.options["event"],"option":a.has("include-body").then(||json!({"body":{"include":true,"embedInlineImage":false}}))}),
                            )
                        } else {
                            json!({"url":a.s("url"),"eventTypes":a.options["event"],"messageType":a.choice("message-type","dooray|slack")?,"enabled":!a.has("disabled")})
                        }
                    }
                    "email" => defined(json!({"emailAddress":a.s("email"),"name":a.opt("name")})),
                    _ => return Err(usage("invalid project operation")),
                };
                if op == "create" {
                    let created = self.write("POST", &path, body).await?;
                    result = json!({"id":created["id"]})
                } else if op == "update" {
                    self.write("PUT", &dest, body).await?;
                } else {
                    return Err(usage("invalid operation"));
                }
            }
        }
        if let Some(file) = self.cache_path(&format!("{kind}s/{pid}"))
            && file.try_exists()?
        {
            fs::remove_file(file)?
        }
        Ok(result)
    }
}
fn flatten(rows: Vec<V>) -> Vec<V> {
    rows.into_iter()
        .flat_map(|v| match v {
            V::Array(a) => a,
            _ => vec![v],
        })
        .collect()
}
