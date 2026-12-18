use super::*;
use dooray_core::{
    mail as protocol,
    schedule::{iso, parse},
};
use settings::adapter;
fn date(v: &V) -> String {
    parse(text(&v["date"])).map(iso).unwrap_or_default()
}
fn display(a: &Args, v: V) {
    if a.name == "mail get" && a.s("format") == "table" {
        let join = |key: &str| {
            array(&v[key])
                .iter()
                .map(text)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let files = array(&v["attachments"])
            .iter()
            .map(|r| format!("{} ({})", cell(&r["filename"]), cell(&r["size"])))
            .collect::<Vec<_>>()
            .join(", ");
        details(
            a,
            "UID DATE FROM TO CC SUBJECT ATTACHMENTS",
            vec![
                cell(&v["uid"]),
                date(&v),
                cell(&v["from"]),
                join("to"),
                join("cc"),
                cell(&v["subject"]),
                files,
            ],
        );
        println!("\n{}", cell(&v["body"]));
        return;
    }
    let rows = items(&v)
        .iter()
        .map(|r| {
            vec![
                cell(&r["uid"]),
                date(r),
                cell(&r["from"]),
                cell(&r["subject"]),
                yes(&r["seen"]),
            ]
        })
        .collect();
    emit(a, v, "UID DATE FROM SUBJECT READ", rows)
}
pub fn execute(a: &Args, file: &Path, mut cfg: V, name: &str) -> Result<()> {
    let p = &mut cfg["profiles"][name];
    if !p.is_object() {
        return Err(usage(
            "no profile to store mail settings in; run dooray auth login first or pass --profile",
        ));
    }
    let m = &mut p["mail"];
    match a.name.as_str() {
        "mail login" => {
            let user = match a.opt("username") {
                Some(s) => s.into(),
                None => line("mail account (email): ", false)?,
            };
            let pass = line("mail password: ", true)?;
            if user.is_empty() || pass.is_empty() {
                return Err(auth("empty mail account or password"));
            }
            let mut incoming = json!({"username":user,"password":pass});
            for protocol in ["imap", "smtp"] {
                for key in ["host", "port"] {
                    let flag = format!("{protocol}-{key}");
                    if let Some(s) = a.opt(&flag) {
                        incoming[format!("{protocol}_{key}")] = if key == "port" {
                            json!(a.number(&flag, 0)?)
                        } else {
                            json!(s)
                        }
                    }
                }
            }
            if !a.has("no-verify") {
                adapter(a, "verify", json!([protocol::settings(&incoming)?]))?;
            }
            for (k, v) in incoming.as_object().unwrap() {
                m[k] = v.clone()
            }
            settings::save(file, &cfg)?;
            info(a, format!("saved mail account for profile \"{name}\""))
        }
        "mail logout" => {
            if let Some(m) = m.as_object_mut() {
                m.remove("username");
                m.remove("password");
            }
            settings::save(file, &cfg)?;
            info(a, format!("removed mail account from profile \"{name}\""))
        }
        cmd => {
            let s = protocol::settings(m)?;
            if cmd == "mail list" {
                let q = defined(
                    json!({"mailbox":a.s("folder"),"unread":a.has("unread").then_some(true),"search":a.opt("search"),"limit":a.number("size",20)?}),
                );
                display(a, adapter(a, "list", json!([s, q]))?);
                return Ok(());
            }
            let original = if cmd == "mail send" {
                None
            } else {
                let (mut uid, folder) = protocol::target(a.arg(0), a.s("folder"))?;
                if uid.is_string() {
                    uid = adapter(a, "uidForMailId", json!([s, uid, folder]))?
                }
                let v = adapter(a, "get", json!([s, uid, folder]))?;
                if cmd == "mail get" {
                    display(a, v);
                    return Ok(());
                }
                Some(v)
            };
            let message = protocol::outgoing(a, &s, original.as_ref())?;
            if original.is_some()
                && !a.has("yes")
                && !ask(
                    a,
                    &format!(
                        "send {} to {}{}?",
                        message["subject"],
                        text(&message["to"][0]),
                        if message["cc"].is_array() {
                            format!(
                                " (cc {})",
                                array(&message["cc"])
                                    .iter()
                                    .map(text)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        } else {
                            String::new()
                        }
                    ),
                )?
            {
                return Ok(());
            }
            let sent = adapter(a, "send", json!([s, message]))?;
            show(a, sent, "MESSAGE_ID", "messageId")
        }
    }
    Ok(())
}
