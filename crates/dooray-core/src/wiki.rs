use super::*;
const W: &str = "/wiki/v1/wikis";
impl Client {
    async fn wiki_ref(&self, s: &str) -> Result<V> {
        let all = self.cached_list("wikis", W, V::Null, 24).await?;
        if let Some(v) = all.iter().find(|v| v["id"] == s || v["project"]["id"] == s) {
            return Ok(v.clone());
        }
        if id(s) {
            return Ok(json!({"id":s,"name":s}));
        }
        find(&all, s, "wiki", "name")
    }
    async fn pages_in(&self, w: &str, parent: Option<&str>) -> Result<Vec<V>> {
        self.list(&format!("{W}/{w}/pages"), json!({"parentPageId":parent}), 0)
            .await
    }
    async fn home_page(&self, w: &V) -> Result<String> {
        if let Some(s) = w["home"]["pageId"].as_str() {
            return Ok(s.into());
        }
        let top = self.pages_in(text(&w["id"]), None).await?;
        top.iter()
            .find(|v| v["root"] == true)
            .or_else(|| top.first())
            .map(|v| cell(&v["id"]))
            .ok_or_else(|| missing("wiki has no pages"))
    }
    async fn page_ref(
        &self,
        r: &str,
        reference: &str,
        known: Option<&str>,
    ) -> Result<(String, String)> {
        let parts = url_parts(r);
        if !parts.is_empty() {
            if parts.len() >= 3
                && parts[0] == "wiki"
                && parts[1..3]
                    .iter()
                    .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
            {
                return Ok((parts[1].clone(), parts[2].clone()));
            }
            return Err(usage("not a wiki page URL"));
        }
        if !id(r) && !r.starts_with('/') {
            return Err(usage("use a page URL, a page id, or a /path with --wiki"));
        }
        let wiki = if let Some(w) = known {
            json!({"id":w})
        } else if !reference.is_empty() {
            self.wiki_ref(reference).await?
        } else if id(r) {
            let v = self.get(&format!("/wiki/v1/pages/{r}"), V::Null).await?;
            json!({"id":v["wikiId"]})
        } else {
            return Err(usage(format!("'{r}': a /path needs --wiki")));
        };
        let w = text(&wiki["id"]);
        if w.is_empty() {
            return Err(missing("page has no wiki id"));
        }
        if id(r) {
            return Ok((w.into(), r.into()));
        }
        let mut parent = self.home_page(&wiki).await?;
        for name in r.split('/').filter(|s| !s.is_empty()) {
            let rows = self.pages_in(w, Some(&parent)).await?;
            let hits: Vec<_> = rows.into_iter().filter(|v| v["subject"] == name).collect();
            parent = cell(&find(&hits, name, "page", "subject")?["id"])
        }
        Ok((w.into(), parent))
    }
    async fn tree(&self, w: &str, id: &str, subject: &str, depth: usize) -> Result<V> {
        let mut children = vec![];
        if depth > 0 {
            for v in self.pages_in(w, Some(id)).await? {
                children.push(
                    Box::pin(self.tree(w, text(&v["id"]), text(&v["subject"]), depth - 1)).await?,
                )
            }
        }
        Ok(json!({"id":id,"subject":subject,"children":children}))
    }
    pub async fn wiki(&self, a: &Args, edit: Editor) -> Result<V> {
        let cmd = a.name.as_str();
        let x = a.arg(0);
        let y = a.arg(1);
        let subject = a.opt("subject").or_else(|| a.opt("title"));
        if cmd == "wiki list" {
            let mut rows = self
                .list(W, V::Null, if a.has("search") { 0 } else { a.limit() })
                .await?;
            rows.retain(|v| {
                text(&v["name"])
                    .to_lowercase()
                    .contains(&a.s("search").to_lowercase())
            });
            if a.limit() > 0 {
                rows.truncate(a.limit())
            }
            return Ok(V::Array(rows));
        }
        if cmd == "wiki tree" || cmd.starts_with("wiki file") {
            let depth = a
                .opt("depth")
                .unwrap_or("3")
                .parse()
                .map_err(|_| usage("--depth must be a non-negative integer"))?;
            let wiki = self.wiki_ref(x).await?;
            let w = text(&wiki["id"]);
            if cmd == "wiki file upload" {
                return self
                    .multipart(&format!("{W}/{w}/files"), y, "file", Some("general"))
                    .await;
            }
            if cmd == "wiki file download" {
                let dest = a.opt("output").unwrap_or(y);
                if !a.has("output") {
                    safe_name(y)?;
                }
                self.download(
                    &format!("{W}/{w}/attachFiles/{y}"),
                    V::Null,
                    Path::new(dest),
                    false,
                )
                .await?;
                return Ok(json!({"attachFileId":y,"path":dest}));
            }
            let home = self.home_page(&wiki).await?;
            let top = self.pages_in(w, None).await?;
            let title = top
                .iter()
                .find(|p| p["id"] == home)
                .and_then(|v| v["subject"].as_str())
                .unwrap_or("Home");
            return self.tree(w, &home, title, depth).await;
        }
        if matches!(cmd, "wiki page list" | "wiki page create") {
            if cmd.ends_with("create") && subject.unwrap_or_default().is_empty() {
                return Err(usage("page create needs --subject"));
            }
            let wiki = self.wiki_ref(a.s("wiki")).await?;
            let w = text(&wiki["id"]);
            let parent = if let Some(p) = a.opt("parent") {
                self.page_ref(p, "", Some(w)).await?.1
            } else {
                self.home_page(&wiki).await?
            };
            if cmd.ends_with("list") {
                return Ok(V::Array(self.pages_in(w, Some(&parent)).await?));
            }
            let members = self.members(&a.many("referrer")).await?;
            let mut ids = a.options.get("attach").cloned().unwrap_or_default();
            for f in a.options.get("file").into_iter().flatten() {
                let v = self
                    .multipart(&format!("{W}/{w}/files"), f, "file", Some("general"))
                    .await?;
                ids.push(cell(first(&[&v["attachFileId"], &v["id"]])))
            }
            let b = defined(
                json!({"parentPageId":parent,"subject":subject,"body":{"mimeType":"text/x-markdown","content":a.s("body")},"referrers":a.has("referrer").then_some(members),"attachFileIds":(!ids.is_empty()).then_some(ids)}),
            );
            let v = self.write("POST", &format!("{W}/{w}/pages"), b).await?;
            return Ok(json!([v, w]));
        }
        if cmd == "wiki page move" && (!a.has("parent") || a.has("first") && a.has("before")) {
            return Err(usage(if !a.has("parent") {
                "page move needs --parent"
            } else {
                "use either --first or --before"
            }));
        }
        if cmd == "wiki page update" && subject.is_none() && !a.has("body") && !a.has("editor") {
            return Err(usage(
                "nothing to update: pass --subject, --body/--body-file or --editor",
            ));
        }
        let (w, id) = self.page_ref(x, a.s("wiki"), None).await?;
        let path = format!("{W}/{w}/pages/{id}");
        match cmd {
            "wiki page get" => self.get(&path, V::Null).await,
            "wiki page delete" => {
                self.write("DELETE", &path, V::Null).await?;
                Ok(json!(id))
            }
            "wiki page links" => Ok(V::Array(
                self.list(
                    &format!("{path}/shared-links"),
                    json!({"valid":!a.has("expired")}),
                    0,
                )
                .await?,
            )),
            "wiki page referrers" => {
                if a.has("set") {
                    self.write(
                        "PUT",
                        &format!("{path}/referrers"),
                        json!({"referrers":self.members(&a.many("set")).await?}),
                    )
                    .await
                } else {
                    Ok(json!(array(&self.get(&path, V::Null).await?["referrers"])))
                }
            }
            "wiki page move" => {
                let target = if let Some(t) = a.opt("to-wiki") {
                    cell(&self.wiki_ref(t).await?["id"])
                } else {
                    w
                };
                let parent = self.page_ref(a.s("parent"), "", Some(&target)).await?.1;
                let before = if let Some(b) = a.opt("before") {
                    Some(self.page_ref(b, "", Some(&target)).await?.1)
                } else {
                    a.has("first").then(|| "0".to_owned())
                };
                self.write("POST",&format!("{path}/move"),defined(json!({"targetParentPageId":parent,"targetWikiId":a.has("to-wiki").then_some(target),"withChildren":!a.has("no-children"),"beforePageId":before}))).await?;
                Ok(json!(id))
            }
            "wiki page update" | "wiki page replace" => {
                let mut output = json!(id);
                let mut body = a.opt("body").map(String::from);
                if cmd.ends_with("replace") {
                    let p = self.get(&path, V::Null).await?;
                    let (content, n, preview) = replace(a, text(&p["body"]["content"]))?;
                    if a.has("dry-run") {
                        return Ok(json!(preview));
                    }
                    body = Some(content);
                    output = json!({"pageId":id,"replaced":n})
                } else if a.has("editor") {
                    let initial = if let Some(s) = body {
                        s
                    } else {
                        cell(&self.get(&path, V::Null).await?["body"]["content"])
                    };
                    body = Some(edit(&initial, false)?)
                }
                if let Some(s) = subject {
                    self.write("PUT", &format!("{path}/title"), json!({"subject":s}))
                        .await?;
                }
                if let Some(s) = body {
                    self.write(
                        "PUT",
                        &format!("{path}/content"),
                        json!({"body":{"mimeType":"text/x-markdown","content":s}}),
                    )
                    .await?;
                }
                Ok(output)
            }
            cmd if cmd.starts_with("wiki page comment") => {
                let base = format!("{path}/comments");
                let one = format!("{base}/{y}");
                match cmd.split_whitespace().last().unwrap() {
                    "list" => Ok(V::Array(self.list(&base, V::Null, a.limit()).await?)),
                    "get" => self.get(&one, V::Null).await,
                    "delete" => self.write("DELETE", &one, V::Null).await,
                    "add" if !a.s("body").is_empty() => Ok(
                        json!({"id":self.write("POST",&base,json!({"body":{"content":a.s("body")}})).await?["id"]}),
                    ),
                    "update" if a.has("body") => {
                        self.write("PUT", &one, json!({"body":{"content":a.s("body")}}))
                            .await
                    }
                    _ => Err(usage("comment needs --body or --body-file")),
                }
            }
            _ => self.attachments(a, &path, Some(&w)).await,
        }
    }
}
