use super::*;
use chrono::{DateTime, Days, FixedOffset, SecondsFormat, Utc};
const CAL: &str = "/calendar/v1/calendars";
const RES: &str = "/reservation/v1/resource-reservations";
const CATS: &str = "/reservation/v1/resource-categories";
const SCOPE: &str = "this|wholeFromThis|whole";
pub fn kst() -> FixedOffset {
    FixedOffset::east_opt(32400).unwrap()
}
pub fn iso(d: DateTime<FixedOffset>) -> String {
    d.with_timezone(&kst())
        .to_rfc3339_opts(SecondsFormat::Secs, false)
}
pub fn parse(s: &str) -> Result<DateTime<FixedOffset>> {
    let t = match s.len() {
        10 => format!("{s}T00:00:00+09:00"),
        16 if s.as_bytes()[10] == b'+' => format!("{}T00:00:00{}", &s[..10], &s[10..]),
        16 => format!("{}:00+09:00", s.replace(' ', "T")),
        19 => format!("{}+09:00", s.replace(' ', "T")),
        _ => s.into(),
    };
    DateTime::parse_from_rfc3339(&t).map_err(|_| {
        usage(format!(
            "invalid date/time: {s} (YYYY-MM-DD, \"YYYY-MM-DD HH:MM\" or ISO-8601)"
        ))
    })
}
pub fn date(s: &str, end: bool) -> Result<String> {
    let t = parse(s)?;
    if s.len() == 10 && end {
        return Ok(format!("{s}T23:59:59+09:00"));
    }
    Ok(if s.len() <= 19 { iso(t) } else { s.to_owned() })
}
pub fn instant(v: &V) -> i64 {
    parse(text(v)).map_or(0, |d| d.timestamp_millis())
}
fn range(a: &Args, days: u64) -> Result<(String, String)> {
    let from = a
        .opt("from")
        .map(parse)
        .transpose()?
        .unwrap_or_else(|| Utc::now().with_timezone(&kst()));
    let to = match a.opt("to") {
        Some(v) if v.len() == 10 => parse(v)? + Days::new(1),
        Some(v) => parse(v)?,
        None => from + Days::new(days),
    };
    if to <= from {
        return Err(usage("--to must be after --from"));
    }
    Ok((iso(from), iso(to)))
}
fn recurrence(a: &Args) -> Result<V> {
    if !a.has("repeat") {
        if ["interval", "until", "byday", "bymonthday", "bymonth"]
            .iter()
            .any(|k| a.has(k))
        {
            return Err(usage("--interval/--until/--by* need --repeat"));
        }
        return Ok(V::Null);
    }
    Ok(defined(
        json!({"frequency":a.choice("repeat","daily|weekly|monthly|yearly")?,"interval":a.number("interval",1)?,"until":a.opt("until").map(|s|date(s,true)).transpose()?,"byday":a.opt("byday"),"bymonthday":a.opt("bymonthday"),"bymonth":a.opt("bymonth"),"timezoneName":"Asia/Seoul"}),
    ))
}
impl Client {
    async fn calendar(&self, s: &str) -> Result<String> {
        if id(s) {
            return Ok(s.to_owned());
        }
        let items = self.list(CAL, V::Null, 0).await?;
        if s.is_empty() {
            return items
                .iter()
                .find(|v| v["me"]["default"] == true)
                .map(|v| cell(&v["id"]))
                .ok_or_else(|| missing("no default calendar; pass --calendar"));
        }
        Ok(cell(&find(&items, s, "calendar", "name")?["id"]))
    }
    async fn schedule_body(&self, a: &Args, create: bool, event: bool) -> Result<V> {
        let whole = a.has("whole-day");
        let time = |key: &str| {
            a.opt(key)
                .map(|s| {
                    if whole {
                        Ok(format!(
                            "{}+09:00",
                            parse(s)?.with_timezone(&kst()).date_naive()
                        ))
                    } else {
                        date(s, false)
                    }
                })
                .transpose()
        };
        let mut v = defined(
            json!({"subject":a.opt("subject"),"startedAt":time("from")?,"endedAt":time("to")?,"wholeDayFlag":(create||whole).then_some(whole),"recurrenceRule":recurrence(a)?}),
        );
        let mut alarms = vec![];
        for m in a.many("alarm") {
            if m.parse::<u64>().is_err() {
                return Err(usage("--alarm takes minutes before the start, e.g. 10"));
            }
            alarms.push(json!({"action":"mail","trigger":format!("TRIGGER:-PT{m}M")}))
        }
        if !event {
            if !alarms.is_empty() {
                v["alarms"] = json!(alarms)
            }
            v["class"] = json!(a.choice("class", "public|private")?);
            v["resourceId"] = json!(a.opt("resource"));
            let scope = a.choice("update-type", SCOPE)?;
            if !create && a.has("repeat") && scope.is_some_and(|s| s != "whole") {
                return Err(usage("changing the recurrence needs --update-type whole"));
            }
            if !create {
                v["updateType"] = json!(scope.or(a.has("repeat").then_some("whole")))
            }
        } else {
            if create || a.has("body") {
                v["body"] = json!({"mimeType":"text/html","content":a.s("body")})
            }
            v["location"] = json!(a.opt("location"));
            let mut to = self.members(&a.many("attendee")).await?;
            for email in a.many("email-attendee") {
                to.push(json!({"type":"emailUser","emailUser":{"emailAddress":email,"name":""}}))
            }
            if !to.is_empty() {
                v["users"]["to"] = json!(to)
            }
            if a.has("cc") {
                v["users"]["cc"] = json!(self.members(&a.many("cc")).await?)
            }
            if !alarms.is_empty() {
                v["personalSettings"]["alarms"] = json!(alarms)
            }
            if a.has("free") {
                v["personalSettings"]["busy"] = json!(false)
            }
            if a.has("private") {
                v["personalSettings"]["class"] = json!("private")
            }
        }
        Ok(defined(v))
    }
    async fn events(&self, a: &Args) -> Result<V> {
        let (mut start, end) = range(a, 7)?;
        let mut calendars = vec![];
        let post = a.choice("post-type", "toMe|toCcMe|fromToCcMe")?;
        let category = a.choice("category", "general|post|milestone")?;
        for s in a.many("calendar") {
            calendars.push(self.calendar(s).await?)
        }
        let mut all = vec![];
        let mut seen = std::collections::HashSet::new();
        while parse(&start)? < parse(&end)? {
            let next = iso((parse(&start)? + Days::new(50)).min(parse(&end)?));
            let page=self.get(&format!("{CAL}/*/events"),json!({"timeMin":start,"timeMax":next,"calendars":calendars,"postType":post,"category":category})).await?;
            for v in array(&page) {
                if seen.insert((cell(&v["id"]), cell(&v["startedAt"]))) {
                    all.push(v.clone())
                }
            }
            if a.limit() > 0 && all.len() >= a.limit() {
                break;
            }
            start = next;
        }
        all.sort_by_key(|v| instant(&v["startedAt"]));
        if a.limit() > 0 {
            all.truncate(a.limit())
        }
        Ok(V::Array(all))
    }
    pub async fn schedule(&self, a: &Args) -> Result<V> {
        let x = a.arg(0);
        let cmd = a.name.as_str();
        let create = cmd.ends_with(" create");
        if matches!(cmd, "calendar event create" | "reservation create")
            && ["subject", "from", "to"].iter().any(|k| a.s(k).is_empty())
        {
            return Err(usage("create needs --subject, --from and --to"));
        }
        match cmd {
            "calendar list" => Ok(V::Array(self.list(CAL, V::Null, a.limit()).await?)),
            "calendar create" => {
                let body = defined(
                    json!({"name":x,"type":if a.has("subscription-url"){"subscription"}else{"private"},"calendarUrl":a.opt("subscription-url"),"me":a.opt("color").map(|s|json!({"color":s}))}),
                );
                Ok(json!({"id":self.write("POST",CAL,body).await?["id"],"name":x}))
            }
            "calendar busy" => {
                let (begin, end) = range(a, 1)?;
                let mut ids = vec![];
                for s in &a.values {
                    ids.push(self.member(s).await?)
                }
                self.write(
                    "POST",
                    "/calendar/v1/fetch-busy-hours",
                    json!({"organizationMemberIds":ids,"beginDateTime":begin,"endDateTime":end}),
                )
                .await
            }
            "calendar get" | "calendar delete" | "calendar members" => {
                let path = format!("{CAL}/{}", self.calendar(x).await?);
                if cmd == "calendar get" {
                    return self.get(&path, V::Null).await;
                }
                if cmd == "calendar delete" {
                    return self.write("DELETE", &path, V::Null).await;
                }
                let mut users = vec![];
                for key in ["member", "group"] {
                    for pair in a.many(key) {
                        let (who,role)=pair.rsplit_once('=').filter(|(w,r)|!w.is_empty()&&matches!(*r,"delegatee"|"all"|"read_write"|"view"|"opaque_view")).ok_or_else(||usage(format!("--{key} {pair}: expected <who>=<delegatee|all|read_write|view|opaque_view>")))?;
                        users.push(if key=="member"{json!({"type":"member","member":{"organizationMemberId":self.member(who).await?},"role":role})}else{json!({"type":"distributionList","distributionList":{"emailAddress":who},"role":role})})
                    }
                }
                if users.is_empty() {
                    return Ok(json!(array(
                        &self.get(&path, V::Null).await?["calendarMemberList"]
                    )));
                }
                self.write(
                    "PUT",
                    &format!("{path}/members"),
                    json!({"calendarMemberList":users}),
                )
                .await
            }
            "calendar event list" => self.events(a).await,
            "calendar event get"
            | "calendar event update"
            | "calendar event delete"
            | "calendar event create" => {
                if !create && !a.has("calendar") {
                    return Err(usage("update needs --calendar"));
                }
                let cal = self.calendar(a.s("calendar")).await?;
                let base = format!("{CAL}/{cal}/events");
                let path = format!("{base}/{x}");
                match cmd {
                    "calendar event get" => self.get(&path, V::Null).await,
                    "calendar event delete" => {
                        self.write(
                            "POST",
                            &format!("{path}/delete"),
                            json!({"deleteType":a.choice("delete-type",SCOPE)?}),
                        )
                        .await
                    }
                    _ => {
                        let body = self.schedule_body(a, create, true).await?;
                        if create {
                            Ok(
                                json!({"id":self.write("POST",&base,body).await?["id"],"calendarId":cal}),
                            )
                        } else {
                            self.write("PUT", &path, body).await
                        }
                    }
                }
            }
            "reservation resource list" => Ok(V::Array(self.list(CATS, V::Null, a.limit()).await?)),
            "reservation resource get" => {
                self.get(&format!("/reservation/v1/resources/{x}"), V::Null)
                    .await
            }
            "reservation resource all" | "reservation resource reservable" => {
                let cat = match a.opt("category") {
                    Some(s) if !id(s) => find(
                        &self.list(CATS, V::Null, 0).await?,
                        s,
                        "resource category",
                        "name",
                    )?["id"]
                        .clone(),
                    s => json!(s),
                };
                let prefix = if cmd.ends_with("all") {
                    ""
                } else {
                    "reservable-"
                };
                Ok(V::Array(
                    self.list(
                        &format!("/reservation/v1/{prefix}resources"),
                        json!({"resourceCategoryId":cat}),
                        a.limit(),
                    )
                    .await?,
                ))
            }
            "reservation list" => {
                let (from, to) = range(a, 7)?;
                Ok(V::Array(
                    self.list(
                        RES,
                        json!({"timeMin":from,"timeMax":to,"resourceIds":a.many("resource")}),
                        a.limit(),
                    )
                    .await?,
                ))
            }
            "reservation get" => self.get(&format!("{RES}/{x}"), V::Null).await,
            "reservation cancel" => {
                self.write(
                    "DELETE",
                    &format!("{RES}/{x}"),
                    json!({"deleteType":a.choice("delete-type",SCOPE)?.unwrap_or("")}),
                )
                .await
            }
            "reservation create" => {
                self.write("POST", RES, self.schedule_body(a, true, false).await?)
                    .await
            }
            "reservation update" => {
                self.write(
                    "PUT",
                    &format!("{RES}/{x}"),
                    self.schedule_body(a, false, false).await?,
                )
                .await
            }
            _ => Err(usage("invalid schedule operation")),
        }
    }
}
