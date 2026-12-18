use super::*;
use dooray_core::drive::*;
pub async fn execute(a: &Args, c: &Client, default: &str) -> Result<()> {
    let x = a.arg(0);
    let y = a.arg(1);
    if a.name == "drive drives" {
        let v = c.drives(a.opt("type"), a.opt("scope")).await?;
        let rows = v
            .iter()
            .map(|r| {
                vec![
                    cell(&r["id"]),
                    r["name"].as_str().unwrap_or("내 드라이브").into(),
                    cell(&r["type"]),
                    cell(&r["project"]["id"]),
                ]
            })
            .collect();
        emit(a, V::Array(v), "ID NAME TYPE PROJECT_ID", rows);
        return Ok(());
    }
    let d = c.resolve_drive(a.opt("drive").unwrap_or(default)).await?;
    let drive = c.drive(&d);
    match a.name.as_str() {
        "drive changes" => {
            let page = c
                .changes(
                    &d,
                    Changes {
                        since: a.opt("since"),
                        file_id: a.opt("file-id"),
                        size: a
                            .opt("size")
                            .map(str::parse)
                            .transpose()
                            .map_err(|_| usage("invalid size"))?,
                    },
                )
                .await?;
            let rows = page
                .iter()
                .map(|r| {
                    let f = &r["file"];
                    let mut path = cell(&f["path"]);
                    if !text(&f["name"]).is_empty() {
                        path = format!(
                            "{}/{}",
                            path.strip_suffix('/').unwrap_or(&path),
                            text(&f["name"])
                        )
                    }
                    vec![
                        cell(&r["revision"]),
                        cell(&r["changeType"]),
                        cell(&f["type"]),
                        path,
                        cell(&f["id"]),
                    ]
                })
                .collect();
            emit(a, V::Array(page), "REVISION CHANGE TYPE PATH FILE_ID", rows);
        }
        "drive list" | "drive get" | "drive upload" => {
            let v = match a.name.as_str() {
                "drive list" => V::Array(
                    drive
                        .list(
                            &drive.resolve(if x.is_empty() { "/" } else { x }).await?,
                            a.limit(),
                        )
                        .await?,
                ),
                "drive upload" => {
                    drive
                        .upload(
                            &drive.resolve(a.opt("parent").unwrap_or("/")).await?,
                            Path::new(x),
                        )
                        .await?
                }
                _ => drive.metadata(&drive.resolve(x).await?).await?,
            };
            let rows = v
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&v))
                .iter()
                .map(|r| {
                    vec![
                        cell(&r["id"]),
                        cell(&r["name"]),
                        if folder(r) { "folder" } else { "file" }.into(),
                        if folder(r) {
                            String::new()
                        } else {
                            cell(&r["size"])
                        },
                    ]
                })
                .collect();
            emit(a, v, "ID NAME TYPE SIZE", rows);
        }
        "drive mkdir" => {
            let id = drive
                .mkdir(&drive.resolve(a.opt("parent").unwrap_or("/")).await?, x)
                .await?;
            show(a, json!({"id":id,"name":x}), "ID NAME", "id name")
        }
        "drive push" | "drive pull" => {
            let push = a.name == "drive push";
            let (local, remote) = if push { (x, y) } else { (y, x) };
            let options = Mirror {
                push,
                delete: a.has("delete"),
                dry_run: a.has("dry-run"),
                force: a.has("force"),
            };
            let stats = mirror(
                &drive,
                Path::new(local),
                &drive.resolve(remote).await?,
                options,
                |kind, p| {
                    info(
                        a,
                        format!(
                            "{}{kind} {p}",
                            if options.dry_run { "[dry-run] " } else { "" }
                        ),
                    )
                },
            )
            .await?;
            show(
                a,
                json!(stats),
                "DOWNLOADED UPLOADED SKIPPED DELETED",
                "downloaded uploaded skipped deleted",
            )
        }
        cmd => {
            let id = drive.resolve(x).await?;
            match cmd {
                "drive download" => {
                    let path = if a.has("output") {
                        a.s("output").to_string()
                    } else {
                        safe_name(text(&drive.metadata(&id).await?["name"]))?.to_owned()
                    };
                    drive.fetch(&id, Path::new(&path)).await?;
                    show(
                        a,
                        json!({"fileId":id,"path":path}),
                        "FILE_ID PATH",
                        "fileId path",
                    )
                }
                "drive update" => show(
                    a,
                    drive.update(&id, Path::new(y)).await?,
                    "ID VERSION",
                    "id version",
                ),
                "drive rename" => {
                    drive.rename(&id, y).await?;
                    show(a, json!({"id":id,"name":y}), "ID NAME", "id name")
                }
                "drive mv" => {
                    let dest = drive.resolve(y).await?;
                    drive.move_to(&id, &dest).await?;
                    show(
                        a,
                        json!({"id":id,"destination":dest}),
                        "ID DESTINATION",
                        "id destination",
                    )
                }
                "drive cp" => {
                    let to = if let Some(s) = a.opt("to-drive") {
                        c.resolve_drive(s).await?
                    } else {
                        d
                    };
                    let dest = c.drive(&to).resolve(y).await?;
                    drive.copy(&id, &to, &dest).await?;
                    show(
                        a,
                        json!({"id":id,"destinationDriveId":to,"destination":dest}),
                        "ID DESTINATION",
                        "id destination",
                    )
                }
                "drive rm" => {
                    if a.has("permanent") {
                        drive.delete(&id).await?;
                        info(a, format!("deleted {id}"))
                    } else {
                        drive.trash(&id).await?;
                        info(a, format!("trashed {id}"))
                    }
                }
                _ => {
                    let action = cmd.trim_start_matches("drive link ");
                    let v = drive
                        .link(
                            &id,
                            y,
                            action,
                            !a.has("expired"),
                            a.opt("scope"),
                            a.opt("expires"),
                        )
                        .await?;
                    match action {
                        "update" | "delete" => info(a, format!("{action}d link {y}")),
                        "create" => show(a, json!({"id":v["id"]}), "ID", "id"),
                        _ => show(
                            a,
                            v,
                            "ID SCOPE EXPIRED_AT URL",
                            "id scope expiredAt sharedLink",
                        ),
                    }
                }
            }
        }
    }
    Ok(())
}
