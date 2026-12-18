use super::*;
pub fn render(a: &Args, v: V) {
    let x = a.arg(0);
    let y = a.arg(1);
    let (cols, keys) = match a.name.as_str() {
        "messenger channel list" => {
            let rows = array(&v)
                .iter()
                .map(|r| {
                    let title = if text(&r["title"]).trim().is_empty() {
                        array(&r["participants"])
                            .iter()
                            .filter(|p| p["organizationMemberId"] != r["meId"])
                            .map(|p| text(&p["name"]))
                            .filter(|n| !n.is_empty())
                            .collect::<Vec<_>>()
                            .join(", ")
                    } else {
                        cell(&r["title"])
                    };
                    vec![
                        cell(&r["id"]),
                        title,
                        cell(&r["type"]),
                        cell(&r["status"]),
                        cell(&r["updatedAt"]),
                    ]
                })
                .collect();
            return emit(a, v, "ID TITLE TYPE STATUS UPDATED", rows);
        }
        "messenger channel create" => ("ID", "id"),
        "messenger channel join" => return info(a, format!("joined {x}")),
        "messenger channel leave" => return info(a, format!("left {x}")),
        "messenger send" if a.has("hook") => {
            return info(a, format!("sent via hook {}", a.s("hook")));
        }
        "messenger send" => ("LOG_ID", "id"),
        "messenger thread" => ("LOG_ID THREAD_CHANNEL_ID", "id channelId"),
        "messenger reply" => ("LOG_ID CHANNEL_ID", "id channelId"),
        "messenger edit" => return info(a, format!("edited {y}")),
        "messenger delete" => return info(a, format!("deleted {y}")),
        "messenger upload" => ("FILE_ID LOG_ID", "fileId logId"),
        "messenger download" => ("FILE_ID PATH", "fileId path"),
        _ if a.has("count-only") => {
            let mut row = vec![cell(&v["channelId"]), cell(&v["latestSeq"])];
            if v["approximate"] == true {
                row.push(if row[1].is_empty() {
                    "0".into()
                } else {
                    format!("<= {}", row[1])
                });
                return emit(a, v, "CHANNEL_ID LATEST_SEQ COUNT", vec![row]);
            }
            row.extend([
                cell(&v["count"]),
                cell(&v["oldest"]),
                cell(&v["newest"]),
                v["byType"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(t, n)| format!("{t}={n}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            ]);
            return emit(
                a,
                v,
                "CHANNEL_ID LATEST_SEQ COUNT OLDEST NEWEST BY_TYPE",
                vec![row],
            );
        }
        _ => {
            let rows = array(&v)
                .iter()
                .map(|r| {
                    let m = &r["sender"]["member"];
                    let name = [&m["name"], &m["organizationMemberId"], &r["type"]]
                        .into_iter()
                        .map(text)
                        .find(|s| !s.is_empty())
                        .unwrap_or_default();
                    vec![
                        cell(&r["id"]),
                        cell(&r["seq"]),
                        cell(&r["sentAt"]),
                        name.into(),
                        text(&r["text"])
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" "),
                        cell(&r["file"]["id"]),
                    ]
                })
                .collect();
            return emit(a, v, "ID SEQ SENT SENDER TEXT FILE", rows);
        }
    };
    show(a, v, cols, keys)
}
