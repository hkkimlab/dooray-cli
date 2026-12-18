use super::*;
pub fn render(a: &Args, v: V) {
    let x = a.arg(0);
    let (cols, keys) = match a.name.as_str() {
        "project list" | "project get" => (
            "ID CODE SCOPE STATE WIKI DRIVE",
            "id code scope state wiki.id drive.id",
        ),
        "project create" | "project member-group list" => ("ID CODE", "id code"),
        "project categories" => ("ID NAME PARENT", "id name parentProjectCategoryId"),
        "project is-creatable" => ("CODE CREATABLE REASON", "code creatable reason"),
        "project milestone list" | "project milestone get" => (
            "ID NAME STATUS STARTED ENDED",
            "id name status startedAt endedAt",
        ),
        "project workflow list" => ("ID NAME CLASS ORDER", "id name class order"),
        "project tag list" | "project tag get" => {
            ("ID NAME COLOR GROUP", "id name color tagGroup.name")
        }
        "project member list" | "project member get" | "project member add" => {
            ("MEMBER_ID ROLE", "organizationMemberId role")
        }
        "project member-group get" => {
            let rows = array(&v["members"])
                .iter()
                .map(|r| {
                    vec![
                        cell(&v["code"]),
                        cell(&r["organizationMember"]["id"]),
                        cell(&r["organizationMember"]["name"]),
                    ]
                })
                .collect();
            return emit(a, v, "GROUP MEMBER_ID NAME", rows);
        }
        "project template list" => ("ID NAME", "id templateName"),
        "project template get" => ("ID NAME SUBJECT", "id templateName subject"),
        "project email get" => ("ID EMAIL NAME", "id emailAddress name"),
        "project workflow create" => return info(a, format!("created workflow {}", a.s("name"))),
        cmd if cmd.ends_with(" create") => ("ID", "id"),
        cmd => {
            return info(
                a,
                match cmd {
                    "project member remove" => format!("removed {x}"),
                    "project workflow delete" => format!(
                        "deleted workflow {}; posts moved to {}",
                        text(&v["name"]),
                        text(&v["to"])
                    ),
                    "project workflow update" => format!("updated workflow {}", text(&v["name"])),
                    "project tag group" => {
                        format!("updated tag group {}", cell(first(&[&v["name"], &v["id"]])))
                    }
                    _ => {
                        let mut words = cmd.split_whitespace().rev();
                        format!("{}d {} {x}", words.next().unwrap(), words.next().unwrap())
                    }
                },
            );
        }
    };
    show(a, v, cols, keys)
}
fn pick(v: &V) -> &V {
    array(v)
        .iter()
        .find(|r| r["default"] == true)
        .unwrap_or(&v[0])
}
pub async fn misc(a: &Args, c: &Client) -> Result<()> {
    if a.name == "stream list" {
        let (v, cursor) = c.stream(a).await?;
        let rows = array(&v)
            .iter()
            .map(|r| {
                let b = &r[text(&r["type"])];
                let f = &b["users"]["from"];
                vec![
                    cell(&r["type"]),
                    cell(first(&[&b["sentAt"], &b["createdAt"], &b["updatedAt"]])),
                    cell(first(&[
                        &f["member"]["name"],
                        &f["emailUser"]["name"],
                        &f["emailUser"]["emailAddress"],
                    ])),
                    cell(first(&[&b["subject"], &b["title"], &b["name"]])),
                ]
            })
            .collect();
        emit(a, v, "TYPE TIME FROM TITLE", rows);
        if !a.has("all") && !cursor.is_empty() {
            info(a, format!("next: --before {cursor}"))
        }
        return Ok(());
    }
    let v = c.common(a).await?;
    match a.name.as_str() {
        "member list" | "member get" => show(
            a,
            v,
            "ID CODE NAME EMAIL",
            "id userCode name externalEmailAddress",
        ),
        "incoming-hook create" => show(a, v, "ID URL", "id url"),
        "incoming-hook delete" => info(a, format!("deleted incoming hook {}", a.arg(0))),
        "incoming-hook get" => {
            let row = vec![
                cell(&v["id"]),
                cell(&v["name"]),
                cell(&v["serviceType"]),
                joined(&v["projects"], "id"),
                cell(&v["url"]),
            ];
            emit(a, v, "ID NAME SERVICE PROJECTS URL", vec![row])
        }
        _ => {
            let rows = items(&v)
                .iter()
                .map(|r| {
                    let p = pick(&r["phones"]);
                    vec![
                        cell(&r["id"]),
                        cell(&r["name"]),
                        cell(&r["company"]),
                        cell(&r["department"]),
                        cell(first(&[
                            &r["emailAddress"],
                            &pick(&r["emails"])["emailAddress"],
                        ])),
                        cell(first(&[&p["numberWithCountryCode"], &p["number"]])),
                    ]
                })
                .collect();
            emit(a, v, "ID NAME COMPANY DEPARTMENT EMAIL PHONE", rows)
        }
    }
    Ok(())
}
