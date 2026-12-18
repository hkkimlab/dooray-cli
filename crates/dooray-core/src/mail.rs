use super::*;
pub fn settings(m: &V) -> Result<V> {
    if text(&m["username"]).is_empty() || text(&m["password"]).is_empty() {
        return Err(auth(
            "mail is not set up for this profile; run \"dooray mail login\"",
        ));
    }
    Ok(
        json!({"username":m["username"],"password":m["password"],"imapHost":m["imap_host"].as_str().unwrap_or("imap.dooray.com"),"imapPort":m["imap_port"].as_u64().unwrap_or(993),"smtpHost":m["smtp_host"].as_str().unwrap_or("smtp.dooray.com"),"smtpPort":m["smtp_port"].as_u64().unwrap_or(465)}),
    )
}
fn address(s: &str) -> &str {
    s.split_once('<')
        .and_then(|(_, s)| s.split_once('>'))
        .map_or(s, |(s, _)| s)
}
pub fn outgoing(a: &Args, s: &V, original: Option<&V>) -> Result<V> {
    let mut m = defined(
        json!({"from":s["username"],"to":a.options.get("to"),"cc":a.options.get("cc"),"bcc":a.options.get("bcc"),"subject":a.opt("subject"),"attachments":a.options.get("attach")}),
    );
    m[if a.has("html") { "html" } else { "text" }] = json!(a.s("body"));
    if let Some(o) = original {
        if a.s("body").is_empty() {
            return Err(usage("mail reply needs --body or --body-file"));
        }
        let to = address(text(first(&[&o["replyTo"], &o["fromAddress"], &o["from"]])));
        if to.is_empty() {
            return Err(usage("missing reply address"));
        }
        let subject = text(&o["subject"]);
        m["subject"] = json!(if subject.to_lowercase().starts_with("re:") {
            subject.into()
        } else {
            format!("Re: {subject}")
        });
        m["to"] = json!([to]);
        let mut cc = vec![];
        if a.has("all") {
            for v in array(&o["to"]).iter().chain(array(&o["cc"])) {
                let addr = address(text(v));
                if !addr.eq_ignore_ascii_case(to)
                    && !addr.eq_ignore_ascii_case(text(&s["username"]))
                    && !cc.contains(&addr)
                {
                    cc.push(addr)
                }
            }
        }
        for extra in a.options.get("cc").into_iter().flatten() {
            if !cc.contains(&extra.as_str()) {
                cc.push(extra)
            }
        }
        if !cc.is_empty() {
            m["cc"] = json!(cc)
        }
        if let Some(id) = o["messageId"].as_str() {
            let refs = array(&o["references"])
                .iter()
                .map(text)
                .chain([id])
                .collect::<Vec<_>>();
            m["inReplyTo"] = json!(id);
            m["references"] = json!(refs.join(" "))
        }
    } else if !a.has("to") || a.s("subject").is_empty() {
        return Err(usage("mail send needs --to and --subject"));
    }
    Ok(m)
}
pub fn target(r: &str, folder: &str) -> Result<(V, String)> {
    if let Ok(uid) = r.parse::<u32>() {
        return Ok((json!(uid), folder.to_owned()));
    }
    if id(r) {
        return Ok((json!(r), folder.to_owned()));
    }
    let parts = url_parts(r);
    if parts.first().is_some_and(|s| s == "mail")
        && let Some(last) = parts.last().filter(|s| id(s))
    {
        let mailbox = if parts.len() == 4 && parts[1] == "systems" {
            &parts[2]
        } else {
            folder
        };
        return Ok((json!(last), mailbox.to_owned()));
    }
    Err(usage(format!(
        "'{r}': use a UID, a Dooray mail id or a mail URL"
    )))
}
