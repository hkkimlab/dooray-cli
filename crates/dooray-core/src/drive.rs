use super::*;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::PathBuf,
};
pub fn folder(v: &V) -> bool {
    v["type"] == "folder" || v["mimeType"] == "application/vnd.dooray-drive.folder"
}
impl Client {
    pub async fn drives(&self, kind: Option<&str>, scope: Option<&str>) -> Result<Vec<V>> {
        self.list("/drive/v1/drives", json!({"type":kind,"scope":scope}), 0)
            .await
    }
    pub async fn resolve_drive(&self, want: &str) -> Result<String> {
        if id(want) {
            return Ok(want.into());
        }
        let mut rows = self.drives(Some("private"), None).await?;
        if want.is_empty() {
            return rows
                .first()
                .map(|v| cell(&v["id"]))
                .ok_or_else(|| missing("no private drive found; pass --drive"));
        }
        rows.extend(self.drives(Some("project"), None).await?);
        for v in &mut rows {
            if v["name"].is_null() {
                v["name"] = json!("내 드라이브")
            }
        }
        Ok(cell(&find(&rows, want, "drive", "name")?["id"]))
    }
    pub fn drive(&self, id: &str) -> Drive<'_> {
        Drive {
            client: self,
            base: format!("/drive/v1/drives/{id}/files"),
        }
    }
}
pub struct Drive<'a> {
    client: &'a Client,
    base: String,
}
impl Drive<'_> {
    fn path(&self, id: &str) -> String {
        format!("{}/{id}", self.base)
    }
    /// Download into caller-owned staging storage. The caller must bind the
    /// existing prefix to the same immutable revision and verify it after fetching.
    pub async fn resume(&self, id: &str, mut file: std::fs::File, total: u64) -> Result<()> {
        use crate::{Body, api, auth, general, missing, url};
        use std::io::{Seek, SeekFrom};
        let mut offset = file.metadata()?.len();
        let target = url(
            &self.client.cfg.base_url,
            &self.path(id),
            &json!({"media":"raw"}),
        )?;
        let mut r = self
            .client
            .exchange(
                "GET",
                target.clone(),
                if offset > 0 && offset < total {
                    Body::Range(offset)
                } else {
                    Body::Empty
                },
                true,
            )
            .await?;
        if r.status().as_u16() == 416 && offset > 0 {
            r = self
                .client
                .exchange("GET", target, Body::Empty, true)
                .await?;
            offset = 0;
        }
        match r.status().as_u16() {
            206 if offset > 0
                && offset < total
                && r.headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    == Some(format!("bytes {offset}-{}/{total}", total - 1).as_str()) => {}
            200 => offset = 0,
            404 => return Err(missing("file not found")),
            n @ (401 | 403) => return Err(auth(format!("download unauthorized ({n})"))),
            n => return Err(api(n.into(), format!("invalid download response {n}"))),
        }
        if r.content_length().is_some_and(|len| len != total - offset)
            || r.headers()
                .get("content-encoding")
                .is_some_and(|v| v != "identity")
        {
            return Err(general("invalid download size or encoding"));
        }
        file.set_len(offset)?;
        file.seek(SeekFrom::Start(offset))?;
        self.client.write_stream(r, file, offset, Some(total)).await
    }
    pub async fn list(&self, parent: &str, limit: usize) -> Result<Vec<V>> {
        self.client
            .list(&self.base, json!({"parentId":parent}), limit)
            .await
    }
    pub async fn resolve(&self, r: &str) -> Result<String> {
        if id(r) {
            return Ok(r.into());
        }
        if !r.starts_with('/') {
            return Err(usage(format!(
                "'{r}': use a file id or an absolute path like /folder/file"
            )));
        }
        let mut cur = self
            .client
            .list(&self.base, json!({"type":"folder","subTypes":"root"}), 0)
            .await?
            .into_iter()
            .find(|v| v["subType"] == "root")
            .ok_or_else(|| missing("drive has no root folder"))?;
        let mut at = String::from("/");
        for name in r.split('/').filter(|s| !s.is_empty()) {
            if !folder(&cur) {
                return Err(missing(format!("{at} is not a folder")));
            }
            let entries = self.list(text(&cur["id"]), 0).await?;
            let hits: Vec<_> = entries
                .iter()
                .filter(|v| v["name"] == name)
                .cloned()
                .collect();
            if hits.is_empty() {
                let names = entries
                    .iter()
                    .take(10)
                    .map(|v| format!("{}{}", cell(&v["name"]), if folder(v) { "/" } else { "" }))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(missing(format!(
                    "no '{name}' in {at}{}",
                    if names.is_empty() {
                        " (empty folder)".into()
                    } else {
                        format!("; entries: {names}")
                    }
                )));
            }
            cur = find(&hits, name, "file", "name")?;
            at = format!("{}/{name}", at.trim_end_matches('/'));
        }
        Ok(cell(&cur["id"]))
    }
    pub async fn metadata(&self, id: &str) -> Result<V> {
        self.client
            .get(&self.path(id), json!({"media":"meta"}))
            .await
    }
    pub async fn rename(&self, id: &str, name: &str) -> Result<V> {
        self.client
            .call(
                "PUT",
                &self.path(id),
                json!({"media":"meta"}),
                json!({"name":name}),
            )
            .await
    }
    pub async fn move_to(&self, id: &str, dest: &str) -> Result<V> {
        self.client
            .call(
                "POST",
                &format!("{}/move", self.path(id)),
                V::Null,
                json!({"destinationFileId":dest}),
            )
            .await
    }
    pub async fn copy(&self, id: &str, drive: &str, dest: &str) -> Result<V> {
        self.client
            .call(
                "POST",
                &format!("{}/copy", self.path(id)),
                V::Null,
                json!({"destinationDriveId":drive,"destinationFileId":dest}),
            )
            .await
    }
    pub async fn delete(&self, id: &str) -> Result<V> {
        self.client
            .call("DELETE", &self.path(id), V::Null, V::Null)
            .await
    }
    pub async fn upload(&self, parent: &str, path: &Path) -> Result<V> {
        self.client
            .upload("POST", &self.base, json!({"parentId":parent}), path, false)
            .await
    }
    pub async fn update(&self, id: &str, path: &Path) -> Result<V> {
        self.client
            .upload("PUT", &self.path(id), json!({"media":"raw"}), path, false)
            .await
    }
    pub async fn link(
        &self,
        file: &str,
        link: &str,
        action: &str,
        valid: bool,
        scope: Option<&str>,
        expires: Option<&str>,
    ) -> Result<V> {
        let mut path = format!("{}/shared-links", self.path(file));
        if !link.is_empty() {
            path.push('/');
            path.push_str(link)
        }
        let c = self.client;
        match action {
            "list" => c.get(&path, json!({"valid":valid})).await,
            "get" => c.get(&path, V::Null).await,
            "delete" => c.call("DELETE", &path, V::Null, V::Null).await,
            "create" | "update" => {
                if scope.is_some_and(|s| {
                    !matches!(s, "member" | "memberAndGuest" | "memberAndGuestAndExternal")
                }) {
                    return Err(usage(
                        "--scope must be one of member|memberAndGuest|memberAndGuestAndExternal",
                    ));
                }
                let end = expires
                    .map(|s| {
                        if chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() {
                            Ok(format!("{s}T23:59:59+09:00"))
                        } else {
                            chrono::DateTime::parse_from_rfc3339(s)
                                .map(|_| s.to_owned())
                                .map_err(|_| usage("invalid date/time"))
                        }
                    })
                    .transpose()?;
                c.call(
                    if action == "create" { "POST" } else { "PUT" },
                    &path,
                    V::Null,
                    defined(json!({"scope":scope,"expiredAt":end})),
                )
                .await
            }
            _ => Err(usage("invalid link action")),
        }
    }
}
#[allow(async_fn_in_trait)]
pub trait DriveOps {
    /// Return a complete folder listing or fail. Partial results are unsafe for deletion.
    async fn children(&self, parent: &str) -> Result<Vec<V>>;
    async fn fetch(&self, id: &str, path: &Path) -> Result<()>;
    async fn send(&self, parent: &str, id: Option<&str>, path: &Path) -> Result<()>;
    async fn mkdir(&self, parent: &str, name: &str) -> Result<String>;
    async fn trash(&self, id: &str) -> Result<()>;
}
impl DriveOps for Drive<'_> {
    async fn children(&self, parent: &str) -> Result<Vec<V>> {
        self.client
            .complete_list(&self.base, json!({"parentId":parent}))
            .await
    }
    async fn fetch(&self, id: &str, path: &Path) -> Result<()> {
        self.client
            .download(&self.path(id), json!({"media":"raw"}), path, false)
            .await
    }
    async fn send(&self, parent: &str, id: Option<&str>, path: &Path) -> Result<()> {
        if let Some(id) = id {
            self.update(id, path).await?;
        } else {
            self.upload(parent, path).await?;
        }
        Ok(())
    }
    async fn mkdir(&self, parent: &str, name: &str) -> Result<String> {
        let v = self
            .client
            .call(
                "POST",
                &format!("{}/create-folder", self.path(parent)),
                V::Null,
                json!({"name":name}),
            )
            .await?;
        v["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .ok_or_else(|| general("missing folder id"))
    }
    async fn trash(&self, id: &str) -> Result<()> {
        self.move_to(id, "trash").await.map(drop)
    }
}
#[derive(Default, Clone, Copy)]
pub struct Mirror {
    pub push: bool,
    pub force: bool,
    pub delete: bool,
    pub dry_run: bool,
}
#[derive(Default, serde::Serialize)]
pub struct Stats {
    pub downloaded: usize,
    pub uploaded: usize,
    pub skipped: usize,
    pub deleted: usize,
}
fn local_entries(dir: &Path, push: bool) -> Result<BTreeMap<String, fs::Metadata>> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| general("invalid file name"))?;
        if push && name.starts_with('.') {
            continue;
        }
        let meta = fs::symlink_metadata(entry.path())?;
        if !meta.is_file() && !meta.is_dir() {
            return Err(general("refusing symlink or special file"));
        }
        entries.insert(name, meta);
    }
    Ok(entries)
}
fn check_path(root: &Path, path: &Path) -> Result<()> {
    for p in path.ancestors() {
        if p.is_symlink() {
            return Err(general("refusing symlink"));
        }
        if p == root {
            break;
        }
    }
    Ok(())
}
/// Stage orphan deletions until all folders have been enumerated successfully.
pub async fn mirror(
    ops: &impl DriveOps,
    root: &Path,
    remote: &str,
    o: Mirror,
    action: impl Fn(&str, &str),
) -> Result<Stats> {
    let mut stats = Stats::default();
    let mut stack = vec![(root.to_owned(), Some(remote.to_owned()))];
    let mut seen = HashSet::new();
    let mut orphans: Vec<(PathBuf, Option<String>, bool)> = vec![];
    let report = |kind: &str, p: &Path| {
        action(
            kind,
            &p.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/"),
        )
    };
    while let Some((dir, parent)) = stack.pop() {
        check_path(root, &dir)?;
        if !o.push && !o.dry_run {
            fs::create_dir_all(&dir)?
        }
        let mut local = if !o.push && !dir.try_exists()? {
            BTreeMap::new()
        } else {
            local_entries(&dir, o.push)?
        };
        let mut by_name = BTreeMap::new();
        if let Some(parent) = &parent {
            if !seen.insert(parent.clone()) {
                return Err(general("cyclic folder listing"));
            }
            for item in ops.children(parent).await? {
                let name = safe_name(text(&item["name"]))?;
                if o.push && name.starts_with('.') {
                    continue;
                }
                if text(&item["id"]).is_empty() || by_name.insert(name.to_owned(), item).is_some() {
                    return Err(general("invalid or duplicate entry"));
                }
            }
        }
        let names: Vec<_> = if o.push {
            local.keys().cloned().collect()
        } else {
            by_name.keys().cloned().collect()
        };
        for name in names {
            let path = dir.join(&name);
            check_path(root, &path)?;
            let meta = local.remove(&name);
            // A spelling that aliases another entry on this filesystem must never
            // be both a download target and an orphan scheduled for deletion.
            if !o.push && meta.is_none() && path.try_exists()? {
                return Err(general(format!("{name}: ambiguous local file name")));
            }
            let item = by_name.remove(&name);
            let rid = item.as_ref().map(|v| text(&v["id"]));
            if let (Some(m), Some(v)) = (&meta, &item)
                && m.is_dir() != folder(v)
            {
                return Err(general(format!("{name}: file/folder conflict")));
            }
            if meta.as_ref().is_some_and(fs::Metadata::is_dir) || item.as_ref().is_some_and(folder)
            {
                let next = if rid.is_none() && !o.dry_run {
                    Some(ops.mkdir(parent.as_deref().unwrap(), &name).await?)
                } else {
                    rid.map(String::from)
                };
                stack.push((path, next));
                continue;
            }
            if !o.force
                && meta.is_some()
                && meta.as_ref().map(fs::Metadata::len)
                    == item.as_ref().and_then(|v| v["size"].as_u64())
            {
                stats.skipped += 1;
                continue;
            }
            if o.push {
                report(if rid.is_some() { "update" } else { "upload" }, &path);
                if !o.dry_run {
                    ops.send(parent.as_deref().unwrap(), rid, &path).await?
                }
                stats.uploaded += 1;
            } else {
                report("download", &path);
                if !o.dry_run {
                    ops.fetch(rid.unwrap(), &path).await?
                }
                stats.downloaded += 1;
            }
        }
        if o.delete {
            for (name, v) in by_name {
                orphans.push((dir.join(name), Some(cell(&v["id"])), false))
            }
            for (name, meta) in local {
                let p = dir.join(name);
                if meta.is_dir() {
                    stack.push((p.clone(), None))
                }
                orphans.push((p, None, meta.is_dir()));
            }
        }
    }
    for (p, id, is_dir) in orphans.into_iter().rev() {
        check_path(root, &p)?;
        if is_dir {
            if !o.dry_run {
                fs::remove_dir(p)?
            }
            continue;
        }
        report("delete", &p);
        if !o.dry_run {
            if let Some(id) = id {
                ops.trash(&id).await?
            } else {
                fs::remove_file(p)?
            }
        }
        stats.deleted += 1;
    }
    Ok(stats)
}
