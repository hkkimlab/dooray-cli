use super::*;
use schedule::{date, instant, parse};
const P: &str = "/project/v1/projects";
const MD: &str = "text/x-markdown";
const HTML: &str = "text/html";
fn filter(key: &str, s: &str) -> Result<String> {
    if regex::Regex::new(r"^(today|thisweek|(prev|next)-[1-9][0-9]*d)$")
        .unwrap()
        .is_match(s)
    {
        return Ok(s.into());
    }
    let (lo, hi) = if s.len() == 10 && !s.contains('~') {
        (s, s)
    } else {
        s.split_once('~')
            .filter(|(l, h)| !l.is_empty() || !h.is_empty())
            .ok_or_else(|| usage(format!("invalid --{key} date range")))?
    };
    let lo = if lo.is_empty() {
        "1970-01-01T00:00:00Z".into()
    } else {
        date(lo, false)?
    };
    let hi = if hi.is_empty() {
        "2999-12-31T23:59:59Z".into()
    } else {
        date(hi, true)?
    };
    if parse(&lo)? >= parse(&hi)? {
        return Err(usage(format!("--{key}: start must be before end")));
    }
    Ok(format!("{lo}~{hi}"))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('[', "&#91;")
        .replace(']', "&#93;")
}
pub fn author(v: &V) -> String {
    let c = &v["creator"];
    cell(first(&[
        &c["member"]["name"],
        &c["emailUser"]["emailAddress"],
        &c["member"]["organizationMemberId"],
    ]))
}
impl Client {
    pub async fn post_ref(&self, r: &str, project: &str) -> Result<(String, String)> {
        let parts = url_parts(r);
        let words: Vec<_> = parts.iter().map(String::as_str).collect();
        let (pid, num) = match words.as_slice() {
            ["task", "to", n, ..] | ["project", "tasks", n, ..] => ("", *n),
            ["task" | "project", p, n, ..] => (*p, *n),
            [] if id(r) => (project, r),
            [] => {
                let (p, n) = r.rsplit_once('/').unwrap_or((project, r));
                if p.is_empty() || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(usage(format!(
                        "'{r}' needs --project (or use project/number, a post id or a URL)"
                    )));
                }
                let p = self.project_id(p).await?;
                let rows = self
                    .list(&format!("{P}/{p}/posts"), json!({"postNumber":n}), 1)
                    .await?;
                let post = rows
                    .first()
                    .ok_or_else(|| missing(format!("no post #{n} in project {p}")))?;
                return Ok((p, cell(&post["id"])));
            }
            _ => {
                return Err(usage(format!(
                    "'{r}' is a {} URL, not a task URL",
                    words[0]
                )));
            }
        };
        if !num.bytes().all(|b| b.is_ascii_digit()) {
            return Err(usage("invalid post ID"));
        }
        let pid = if pid.is_empty() {
            cell(
                &self
                    .get(&format!("/project/v1/posts/{num}"), V::Null)
                    .await?["project"]["id"],
            )
        } else if words.is_empty() {
            self.project_id(pid).await?
        } else {
            pid.into()
        };
        if pid.is_empty() {
            return Err(missing("post has no project"));
        }
        Ok((pid, num.into()))
    }
    async fn post_query(&self, a: &Args, pid: &str) -> Result<V> {
        let classes = a.many("status");
        if classes
            .iter()
            .any(|s| !matches!(*s, "backlog" | "registered" | "working" | "closed"))
        {
            return Err(usage(
                "--status must be one of backlog|registered|working|closed",
            ));
        }
        let mut q = json!({"postWorkflowClasses":classes});
        for (k, target) in [
            ("workflow", "postWorkflowIds"),
            ("milestone", "milestoneIds"),
            ("tag", "tagIds"),
            ("to", "toMemberIds"),
            ("from", "fromMemberIds"),
            ("cc", "ccMemberIds"),
        ] {
            let mut refs = a.many(k);
            if k == "to" {
                refs.extend(a.many("assignee"))
            }
            let mut ids = vec![];
            for r in refs {
                ids.push(if target.ends_with("MemberIds") {
                    self.member(r).await?
                } else {
                    self.lookup_id(pid, k, r).await?
                })
            }
            q[target] = json!(ids)
        }
        if a.has("unassigned") {
            q["toMemberSize"] = json!(0)
        }
        if let Some(r) = a.opt("parent") {
            q["parentPostId"] = json!(self.post_ref(r, pid).await?.1)
        }
        q["postNumber"] = json!(a.opt("number"));
        q["subjects"] = json!(a.opt("subject"));
        for k in ["created", "updated", "due"] {
            if let Some(s) = a.opt(k) {
                q[format!("{k}At")] = json!(filter(k, s)?)
            }
        }
        q["order"] = json!(a.choice(
            "order",
            "createdAt|-createdAt|postUpdatedAt|-postUpdatedAt|postDueAt|-postDueAt"
        )?);
        Ok(q)
    }
    async fn decorate(&self, a: &Args, body: String, html: bool) -> Result<String> {
        if !a.has("mention") && !a.has("link-task") {
            return Ok(body);
        }
        if html {
            return Err(usage(
                "--mention/--link-task need a markdown body (the HTML link form is unconfirmed)",
            ));
        }
        let me = self.cached_me().await?;
        let org = text(&me["defaultOrganization"]["id"]);
        let mut names = vec![];
        let mut links = vec![];
        for who in a.many("mention") {
            let mid = self.member(who).await?;
            let m = self
                .get(&format!("/common/v1/members/{mid}"), V::Null)
                .await?;
            let kind = if m["id"] == me["id"] { "me" } else { "member" };
            names.push(format!(
                "[@{}](dooray://{org}/members/{mid} \"{kind}\")",
                escape(text(&m["name"]))
            ))
        }
        for r in a.many("link-task") {
            let (pid, id) = self.post_ref(r, "").await?;
            let p = self.get(&format!("{P}/{pid}/posts/{id}"), V::Null).await?;
            links.push(format!(
                "[{}](dooray://{org}/tasks/{id})",
                escape(&format!(
                    "{} {}",
                    cell(first(&[&p["taskNumber"], &p["id"]])),
                    text(&p["subject"])
                ))
            ))
        }
        Ok([names.join(" "), body, links.join("\n")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"))
    }
    pub(crate) async fn cached_me(&self) -> Result<V> {
        if let Some(v) = self.cached("me", 24) {
            return Ok(v);
        }
        let m = self.me().await?;
        self.store("me", &m)?;
        Ok(m)
    }
    async fn post_body(&self, a: &Args, pid: &str, cur: &V, edit: Editor) -> Result<V> {
        let create = a.name == "post create";
        let subject = a
            .opt("subject")
            .or_else(|| a.opt("title"))
            .unwrap_or(text(&cur["subject"]));
        if create && subject.is_empty() {
            return Err(usage(
                "post create needs --subject (or a template with a subject)",
            ));
        }
        let mime = if a.has("html") {
            HTML
        } else {
            cur["body"]["mimeType"].as_str().unwrap_or(MD)
        };
        if !create && a.has("html") && !a.has("body") && !a.has("editor") {
            return Err(usage(
                "--html needs a new body (--body/--body-file/--editor); the current text is not converted",
            ));
        }
        let mut content = a
            .opt("body")
            .unwrap_or(text(&cur["body"]["content"]))
            .to_owned();
        if a.has("editor") {
            content = edit(&content, mime == HTML)?
        }
        let mut b = defined(
            json!({"subject":subject,"body":{"mimeType":mime,"content":content},"priority":cur["priority"],"milestoneId":cur["milestone"]["id"]}),
        );
        if !create {
            for k in ["dueDate", "dueDateFlag"] {
                if !cur[k].is_null() {
                    b[k] = cur[k].clone()
                }
            }
        }
        if let Some(p) = a.choice("priority", "highest|high|normal|low|lowest|none")? {
            b["priority"] = json!(p)
        } else if create && b["priority"].is_null() {
            b["priority"] = json!("none")
        }
        if let Some(due) = a.opt("due") {
            b["dueDate"] = json!(date(due, true)?);
            b["dueDateFlag"] = json!(true)
        }
        if a.has("tag") {
            let mut tags = vec![];
            for t in a.many("tag") {
                tags.push(self.lookup_id(pid, "tag", t).await?)
            }
            b["tagIds"] = json!(tags)
        } else if create {
            if cur["tagIds"].is_array() {
                b["tagIds"] = cur["tagIds"].clone()
            } else if cur["tags"].is_array() {
                b["tagIds"] = V::Array(
                    array(&cur["tags"])
                        .iter()
                        .map(|v| v["id"].clone())
                        .collect(),
                )
            }
        }
        for k in ["to", "cc"] {
            let group = format!("{k}-group");
            let users = if a.has(k) || a.has(&group) {
                let mut users = self.members(&a.many(k)).await?;
                for g in a.many(&group) {
                    users.push(json!({"type":"group","group":{"projectMemberGroupId":self.lookup_id(pid,"member-group",g).await?}}))
                }
                users
            } else {
                array(&cur["users"][k]).iter().map(|v|if create{v.clone()}else{defined(json!({"type":v["type"],"member":v["member"],"emailUser":v["emailUser"],"group":v["group"]}))}).collect()
            };
            b["users"][k] = V::Array(users)
        }
        if let Some(m) = a.opt("milestone") {
            b["milestoneId"] = json!(self.lookup_id(pid, "milestone", m).await?)
        }
        if create && let Some(parent) = a.opt("parent") {
            b["parentPostId"] = json!(self.post_ref(parent, pid).await?.1)
        }
        b["body"]["content"] = json!(self.decorate(a, content, mime == HTML).await?);
        Ok(b)
    }
    pub async fn post(&self, a: &Args, edit: Editor) -> Result<V> {
        let cmd = a.name.as_str();
        let x = a.arg(0);
        let y = a.arg(1);
        if matches!(cmd, "post list" | "post search" | "post create") {
            let r = if cmd == "post search" {
                if y.is_empty() { a.s("project") } else { x }
            } else {
                a.opt("project").unwrap_or(x)
            };
            if r.is_empty() {
                return Err(usage(format!(
                    "{cmd} needs a project (argument or --project)"
                )));
            }
            let pid = self.project_id(r).await?;
            let base = format!("{P}/{pid}/posts");
            if cmd != "post create" {
                let q = if cmd == "post search" {
                    json!({"subjects":if y.is_empty(){x}else{y},"order":"-createdAt"})
                } else {
                    self.post_query(a, &pid).await?
                };
                return Ok(V::Array(self.list(&base, q, a.limit()).await?));
            }
            let tpl = if let Some(t) = a.opt("template") {
                let id = self.lookup_id(&pid, "template", t).await?;
                self.get(
                    &format!("{P}/{pid}/templates/{id}"),
                    json!({"interpolation":true}),
                )
                .await?
            } else {
                V::Null
            };
            let mut b = self.post_body(a, &pid, &tpl, edit).await?;
            if a.has("dry-run") {
                return Ok(b);
            }
            if a.has("draft") {
                b["projectId"] = json!(pid);
                return self.write("POST", "/project/v1/post-drafts", b).await;
            }
            let created = self.write("POST", &base, b).await?;
            let id = text(&created["id"]);
            if let Some(w) = a.opt("workflow") {
                self.write(
                    "POST",
                    &format!("{base}/{id}/set-workflow"),
                    json!({"workflowId":self.lookup_id(&pid,"workflow",w).await?}),
                )
                .await?;
            }
            return Ok(json!({"id":id,"projectId":pid}));
        }
        let (pid, id) = self.post_ref(x, a.s("project")).await?;
        let path = format!("{P}/{pid}/posts/{id}");
        match cmd {
            "post get" => self.get(&path, V::Null).await,
            "post update" | "post replace" => {
                let cur = self.get(&path, V::Null).await?;
                let mut b = self.post_body(a, &pid, &cur, edit).await?;
                if cmd == "post replace" {
                    let (body, n, preview) = replace(a, text(&cur["body"]["content"]))?;
                    if a.has("dry-run") {
                        return Ok(json!(preview));
                    }
                    b["body"]["content"] = json!(body);
                    self.write("PUT", &path, b).await?;
                    return Ok(json!({"postId":id,"replaced":n}));
                }
                if a.has("dry-run") {
                    return Ok(b);
                }
                self.write("PUT", &path, b).await?;
                if let Some(p) = a.opt("parent") {
                    self.write(
                        "POST",
                        &format!("{path}/set-parent-post"),
                        json!({"parentPostId":self.post_ref(p,a.s("project")).await?.1}),
                    )
                    .await?;
                }
                Ok(json!(cur["taskNumber"].as_str().unwrap_or(&id)))
            }
            "post done" => {
                self.write("POST", &format!("{path}/set-done"), V::Null)
                    .await?;
                Ok(json!(id))
            }
            "post workflow" | "post reopen" => {
                let wf = self
                    .lookup(
                        &pid,
                        "workflow",
                        if cmd == "post reopen" {
                            "registered"
                        } else {
                            y
                        },
                    )
                    .await?;
                let b = json!({"workflowId":wf["id"]});
                if let Some(m) = a.opt("member") {
                    let mid = if m == "me" {
                        "me".to_owned()
                    } else {
                        self.member(m).await?
                    };
                    self.write("PUT", &format!("{path}/to/{mid}"), b).await?;
                } else {
                    self.write("POST", &format!("{path}/set-workflow"), b)
                        .await?;
                }
                Ok(json!({"id":id,"workflow":wf["id"],"name":wf["name"]}))
            }
            "post move" => {
                self.write("POST",&format!("{path}/move"),json!({"targetProjectId":self.project_id(a.s("to-project")).await?,"includeSubPosts":!a.has("no-sub-posts")})).await?;
                Ok(json!(id))
            }
            "post parent" => {
                let parent = self.post_ref(y, a.s("project")).await?.1;
                self.write(
                    "POST",
                    &format!("{path}/set-parent-post"),
                    json!({"parentPostId":parent}),
                )
                .await?;
                Ok(json!([id, parent]))
            }
            cmd if cmd.starts_with("post comment") => self.comments(a, &path).await,
            _ => self.attachments(a, &path, None).await,
        }
    }
    async fn comments(&self, a: &Args, base: &str) -> Result<V> {
        let logs = format!("{base}/logs");
        let one = format!("{logs}/{}", a.arg(1));
        let cmd = a.name.as_str();
        let mut mime = if a.has("html") {
            HTML.to_owned()
        } else {
            MD.to_owned()
        };
        match cmd {
            "post comment delete" => self.write("DELETE", &one, V::Null).await,
            "post comment update" => {
                if !a.has("body") {
                    return Err(usage("comment update needs --body or --body-file"));
                }
                if !a.has("html") {
                    mime = self.get(&one, V::Null).await?["body"]["mimeType"]
                        .as_str()
                        .unwrap_or(MD)
                        .into()
                }
                self.write(
                    "PUT",
                    &one,
                    json!({"body":{"mimeType":mime,"content":a.s("body")}}),
                )
                .await
            }
            "post comment add" => {
                if a.s("body").is_empty() && !a.has("file") {
                    return Err(usage("comment add needs --body/--body-file (or --file)"));
                }
                let mut ids = vec![];
                for f in a.options.get("file").into_iter().flatten() {
                    ids.push(
                        self.upload(
                            "POST",
                            &format!("{base}/files"),
                            V::Null,
                            Path::new(f),
                            false,
                        )
                        .await?["id"]
                            .clone(),
                    )
                }
                let r=self.write("POST",&logs,defined(json!({"body":{"mimeType":mime,"content":a.s("body")},"attachFileIds":(!ids.is_empty()).then_some(&ids)}))).await?;
                Ok(json!({"id":r["id"],"attachFileIds":ids}))
            }
            _ => {
                let latest = cmd.ends_with("latest");
                let get = cmd.ends_with("get");
                let since = a
                    .opt("since")
                    .map(parse)
                    .transpose()?
                    .map(|t| t.timestamp_millis());
                let limit = if latest {
                    a.number("count", 1)?
                } else if since.is_some() || a.has("author") {
                    0
                } else {
                    a.limit()
                };
                let mut rows = if get {
                    vec![self.get(&one, V::Null).await?]
                } else {
                    self.list(
                        &logs,
                        json!({"order":if latest||a.has("desc"){"-createdAt"}else{"createdAt"}}),
                        limit,
                    )
                    .await?
                };
                let mut names = std::collections::HashMap::new();
                for row in &mut rows {
                    let Some(m) = row.pointer_mut("/creator/member") else {
                        continue;
                    };
                    if let Some(mid) = m["organizationMemberId"].as_str()
                        && text(&m["name"]).is_empty()
                    {
                        if !names.contains_key(mid) {
                            let member = self
                                .get(&format!("/common/v1/members/{mid}"), V::Null)
                                .await
                                .unwrap_or_default();
                            names.insert(
                                mid.to_owned(),
                                member["name"].as_str().unwrap_or(mid).to_owned(),
                            );
                        }
                        m["name"] = json!(names[mid]);
                    }
                }
                if get {
                    return Ok(rows.remove(0));
                }
                rows.retain(|r| {
                    since.is_none_or(|t| instant(&r["createdAt"]) >= t)
                        && author(r).contains(a.s("author"))
                });
                if !latest && a.limit() > 0 {
                    rows.truncate(a.limit())
                }
                Ok(V::Array(rows))
            }
        }
    }
}
