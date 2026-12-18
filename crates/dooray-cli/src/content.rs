use super::*;
fn users(v: &V) -> String {
    items(v)
        .iter()
        .map(|u| {
            cell(first(&[
                &u["member"]["name"],
                &u["emailUser"]["emailAddress"],
                &u["group"]["code"],
            ]))
        })
        .collect::<Vec<_>>()
        .join(", ")
}
fn tree(v: &V, depth: usize) {
    println!(
        "{}{}  ({})",
        "  ".repeat(depth),
        text(&v["subject"]),
        text(&v["id"])
    );
    for child in array(&v["children"]) {
        tree(child, depth + 1)
    }
}
pub fn render(a: &Args, mut v: V) {
    let cmd = a.name.as_str();
    let table = a.s("format") == "table";
    let y = a.arg(1);
    if a.has("dry-run") {
        if v.is_string() {
            println!("{}", text(&v))
        } else {
            println!("{v:#}")
        }
        return;
    }
    let (cols, keys) = match cmd {
        "post list" | "post search" | "post get" => {
            let rows: Vec<_> = items(&v)
                .iter()
                .map(|p| {
                    vec![
                        cell(&p["id"]),
                        cell(first(&[&p["taskNumber"], &p["number"]])),
                        cell(&p["subject"]),
                        cell(first(&[&p["workflow"]["name"], &p["workflowClass"]])),
                        cell(&p["priority"]),
                        users(&p["users"]["to"]),
                    ]
                })
                .collect();
            if table && cmd == "post get" {
                let mut vals = rows[0][..5].to_vec();
                for k in ["from", "to", "cc"] {
                    vals.push(users(&v["users"][k]))
                }
                vals.extend([
                    cell(&v["dueDate"]),
                    cell(&v["milestone"]["name"]),
                    array(&v["tags"])
                        .iter()
                        .map(|t| cell(first(&[&t["name"], &t["id"]])))
                        .collect::<Vec<_>>()
                        .join(", "),
                    cell(&v["parent"]["id"]),
                    cell(&v["createdAt"]),
                    cell(&v["updatedAt"]),
                ]);
                details(
                    a,
                    "ID NUMBER SUBJECT WORKFLOW PRIORITY FROM TO CC DUE MILESTONE TAGS PARENT CREATED UPDATED",
                    vals,
                );
                if !text(&v["body"]["content"]).is_empty() {
                    println!("\n{}", text(&v["body"]["content"]))
                }
                return;
            }
            return emit(a, v, "ID NUMBER SUBJECT WORKFLOW PRIORITY ASSIGNEES", rows);
        }
        "post create" if a.has("draft") => ("DRAFT_ID URL", "id url"),
        "post create" => ("ID PROJECT_ID", "id projectId"),
        "post update" => return info(a, format!("updated post {}", cell(&v))),
        "post replace" => ("ID REPLACED", "postId replaced"),
        "post done" => return info(a, format!("done {}", cell(&v))),
        "post move" => return info(a, format!("moved {} to {}", cell(&v), a.s("to-project"))),
        "post parent" => {
            return info(
                a,
                format!("set parent of {} to {}", cell(&v[0]), cell(&v[1])),
            );
        }
        "post reopen" | "post workflow" => {
            let row = vec![cell(&v["id"]), cell(&v["name"])];
            v.as_object_mut().unwrap().remove("name");
            return emit(a, v, "ID WORKFLOW", vec![row]);
        }
        "wiki list" => ("ID NAME TYPE PROJECT_ID", "id name type project.id"),
        "wiki tree" => {
            if a.s("format") == "json" {
                println!("{v:#}")
            } else {
                tree(&v, 0)
            }
            return;
        }
        "wiki page get" if table => {
            show(a, v.clone(), "ID SUBJECT UPDATED", "id subject updatedAt");
            println!("\n{}", cell(&v["body"]["content"]));
            return;
        }
        "wiki page list" | "wiki page get" => ("ID SUBJECT UPDATED", "id subject updatedAt"),
        "wiki page create" => {
            let row = vec![cell(&v[0]["id"]), cell(first(&[&v[0]["wikiId"], &v[1]]))];
            return emit(a, v[0].take(), "ID WIKI_ID", vec![row]);
        }
        "wiki page replace" => ("ID REPLACED", "pageId replaced"),
        "wiki page update" | "wiki page delete" | "wiki page move" => {
            return info(
                a,
                format!(
                    "{}d page {}",
                    cmd.split_whitespace().last().unwrap(),
                    cell(&v)
                ),
            );
        }
        "wiki page links" => {
            let rows = array(&v)
                .iter()
                .map(|r| {
                    vec![
                        cell(&r["id"]),
                        cell(&r["scope"]),
                        if r["includeDescendants"] == true {
                            "yes"
                        } else {
                            "no"
                        }
                        .into(),
                        cell(&r["sharedLink"]),
                    ]
                })
                .collect();
            return emit(a, v, "ID SCOPE DESCENDANTS URL", rows);
        }
        "wiki page referrers" if a.has("set") => {
            return info(a, format!("set {} referrer(s)", a.many("set").len()));
        }
        "wiki page referrers" => ("MEMBER_ID", "member.organizationMemberId"),
        "wiki file download" => ("ATTACH_ID PATH", "attachFileId path"),
        "wiki page file upload" => {
            show(
                a,
                v[0].clone(),
                "ID ATTACH_ID NAME SIZE TYPE",
                "id attachFileId name size type",
            );
            if table && a.s("type") == "inline_image" {
                println!(
                    "\nmarkdown: ![{}](/wikis/{}/files/{})",
                    cell(&v[0]["name"]),
                    cell(&v[1]),
                    cell(first(&[&v[0]["attachFileId"], &v[0]["id"]]))
                )
            }
            return;
        }
        "wiki page file list" | "wiki file upload" => (
            "ID ATTACH_ID NAME SIZE TYPE",
            "id attachFileId name size type",
        ),
        "post file list" => ("ID NAME SIZE MIME", "id name size mimeType"),
        "post file upload" | "wiki page comment add" => ("ID", "id"),
        "post comment add" => {
            let row = vec![
                cell(&v["id"]),
                array(&v["attachFileIds"])
                    .iter()
                    .map(cell)
                    .collect::<Vec<_>>()
                    .join(", "),
            ];
            return emit(a, v, "ID FILES", vec![row]);
        }
        _ if cmd.contains(" file download") => ("FILE_ID PATH", "fileId path"),
        _ if cmd.ends_with(" delete") || cmd.ends_with(" update") => {
            let what = if cmd.contains("comment") {
                "comment"
            } else if cmd.starts_with("wiki") {
                "page file"
            } else {
                "attachment"
            };
            return info(
                a,
                format!(
                    "{} {what} {y}",
                    if cmd.ends_with("delete") {
                        "deleted"
                    } else {
                        "updated"
                    }
                ),
            );
        }
        _ => {
            let rows = items(&v)
                .iter()
                .map(|r| {
                    vec![
                        cell(&r["id"]),
                        cell(&r["createdAt"]),
                        post::author(r),
                        text(&r["body"]["content"])
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(80)
                            .collect(),
                    ]
                })
                .collect();
            let body = if table
                && (cmd.ends_with("get")
                    || cmd.ends_with("latest") && a.s("count") == "1" && !array(&v).is_empty())
            {
                Some(cell(&items(&v)[0]["body"]["content"]))
            } else {
                None
            };
            emit(a, v, "ID CREATED AUTHOR BODY", rows);
            if let Some(s) = body {
                println!("\n{s}")
            }
            return;
        }
    };
    show(a, v, cols, keys)
}
