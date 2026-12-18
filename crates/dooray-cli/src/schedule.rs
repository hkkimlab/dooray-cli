use super::*;
pub fn render(a: &Args, v: V) {
    let x = a.arg(0);
    let (cols, keys) = match a.name.as_str() {
        "calendar list" => {
            let rows = array(&v)
                .iter()
                .map(|r| {
                    vec![
                        cell(&r["id"]),
                        cell(&r["name"]),
                        cell(&r["type"]),
                        if r["me"]["default"] == true { "*" } else { "" }.into(),
                    ]
                })
                .collect();
            return emit(a, v, "ID NAME TYPE DEFAULT", rows);
        }
        "calendar get" => ("ID NAME TYPE", "id name type"),
        "calendar create" => ("ID NAME", "id name"),
        "calendar members" if v.is_array() => {
            let rows = array(&v)
                .iter()
                .map(|r| {
                    vec![
                        cell(&r["type"]),
                        cell(first(&[
                            &r["member"]["organizationMemberId"],
                            &r["distributionList"]["emailAddress"],
                        ])),
                        cell(&r["role"]),
                    ]
                })
                .collect();
            return emit(a, v, "TYPE WHO ROLE", rows);
        }
        "calendar busy" => {
            let mut rows = vec![];
            for r in array(&v) {
                for b in array(&r["busyHours"]) {
                    rows.push(vec![
                        cell(first(&[&r["member"]["name"], &r["member"]["id"]])),
                        cell(&b["startedAt"]),
                        cell(&b["endedAt"]),
                    ])
                }
            }
            return emit(a, v, "MEMBER START END", rows);
        }
        "calendar event get" | "calendar event list" => (
            "ID SUBJECT START END CALENDAR",
            "id subject startedAt endedAt calendar.name",
        ),
        "calendar event create" => ("ID CALENDAR_ID", "id calendarId"),
        "reservation resource list" => ("ID TYPE NAME", "id type name"),
        cmd if cmd.starts_with("reservation resource") => {
            let rows = items(&v)
                .iter()
                .map(|r| vec![cell(&r["id"]), cell(&r["name"]), yes(&r["use"])])
                .collect();
            return emit(a, v, "ID NAME USE", rows);
        }
        "reservation list" | "reservation get" => (
            "ID RESOURCE SUBJECT START END",
            "id resource.name subject startedAt endedAt",
        ),
        "reservation create" => ("ID MASTER_ID", "id masterResourceReservationId"),
        cmd => {
            return info(
                a,
                match cmd {
                    "calendar delete" => format!("deleted calendar {x}"),
                    "calendar members" => format!(
                        "set {} member(s) on calendar {x}",
                        a.many("member").len() + a.many("group").len()
                    ),
                    "calendar event delete" => format!("deleted event {x}"),
                    "calendar event update" => format!("updated event {x}"),
                    "reservation cancel" => format!("cancelled reservation {x}"),
                    _ => format!("updated reservation {x}"),
                },
            );
        }
    };
    show(a, v, cols, keys)
}
