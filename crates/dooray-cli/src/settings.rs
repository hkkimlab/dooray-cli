use super::*;
use std::io::Write;
pub fn save(file: &Path, cfg: &V) -> Result<()> {
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let yaml: serde_yaml::Value =
        serde_yaml::from_str(&cfg.to_string()).map_err(|_| general("invalid configuration"))?;
    serde_yaml::to_writer(&mut tmp, &yaml).map_err(|_| general("write config failed"))?;
    tmp.persist(file).map_err(|e| e.error)?;
    Ok(())
}
pub fn adapter(a: &Args, operation: &str, args: V) -> Result<V> {
    use std::process::{Command, Stdio};
    let script = env::var_os("DOORAY_NODE_ADAPTER")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../npm/adapter.mjs"));
    let mut child = Command::new(env::var_os("DOORAY_NODE").unwrap_or_else(|| "node".into()))
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(
        json!({"operation":operation,"args":args,"quiet":a.has("quiet")})
            .to_string()
            .as_bytes(),
    )?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let kind = match out.status.code() {
            Some(2) => Kind::Usage,
            Some(3) => Kind::Auth,
            Some(4) => Kind::Missing,
            Some(5) => Kind::Api,
            _ => Kind::General,
        };
        return Err(Error {
            kind,
            message: if operation == "sso" {
                "SSO failed; check credentials, Playwright and Chrome/Chromium".into()
            } else {
                format!("mail {operation} failed")
            },
            api_code: 0,
        });
    }
    serde_json::from_slice(&out.stdout).map_err(|_| general("invalid adapter response"))
}
pub fn cache(name: &str) -> PathBuf {
    let mut safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_.-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.trim_matches('.').is_empty() {
        safe.insert(0, '_')
    }
    home("cache").join(safe)
}
pub fn completion(a: &Args) -> Result<()> {
    print!(
        "{}",
        match a.arg(0) {
            "bash" => include_str!("../completions/bash"),
            "zsh" => include_str!("../completions/zsh"),
            "fish" => include_str!("../completions/fish"),
            _ => return Err(usage("shell must be one of bash|zsh|fish")),
        }
    );
    Ok(())
}
pub fn candidates(raw: &[String]) {
    let schema: Schema = serde_json::from_str(include_str!("../commands.json")).unwrap();
    let mut cmd = &schema;
    let mut words = raw.iter();
    while let Some(word) = words.next() {
        if word.starts_with('-') {
            if cmd.opts.iter().chain(&schema.opts).any(|o| {
                o.0.contains('<')
                    && o.0
                        .split_whitespace()
                        .any(|s| s.trim_end_matches(',') == word)
            }) {
                words.next();
            }
        } else if let Some(sub) = cmd
            .children
            .iter()
            .find(|s| s.name == *word || s.aliases.contains(word))
        {
            cmd = sub
        } else {
            break;
        }
    }
    for sub in &cmd.children {
        if !sub.name.starts_with("__") {
            println!("{}", sub.name)
        }
    }
    for opt in cmd
        .opts
        .iter()
        .chain(schema.opts.iter().filter(|_| cmd.name != "dooray"))
    {
        if opt.0.starts_with("--profile ") {
            println!("--version");
        }
        println!(
            "{}",
            opt.0
                .split_whitespace()
                .find(|v| v.starts_with("--"))
                .unwrap()
        )
    }
}
pub async fn execute(a: &Args, file: &Path, mut cfg: V, name: &str) -> Result<()> {
    let mut names: Vec<_> = cfg["profiles"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    names.sort();
    let x = a.arg(0);
    let p = &cfg["profiles"][name];
    match a.name.as_str() {
        "auth login" | "auth sso" => return login(a, file, cfg, name),
        "auth list" => {
            let rows = names
                .iter()
                .map(|n| {
                    json!({
                        "name": n, "env": text(&cfg["profiles"][n]["env"]),
                        "default": if cfg["default_profile"] == *n {"*"} else {""}
                    })
                })
                .collect();
            show(a, V::Array(rows), " NAME ENV", "default name env");
        }
        "auth remove" => {
            if cfg["profiles"].as_object_mut().unwrap().remove(x).is_none() {
                return Err(missing(format!("no such profile: {x}")));
            }
            if cfg["default_profile"] == x {
                cfg["default_profile"] =
                    json!(names.iter().find(|n| *n != x).cloned().unwrap_or_default());
            }
            save(file, &cfg)?;
            info(a, format!("removed profile \"{x}\""));
        }
        "auth status" => {
            let config = setup(a, &cfg, name)?;
            let base = config.base_url.clone();
            let me = Client::new(config)?.me().await?;
            let env = a
                .opt("env")
                .or_else(|| p["env"].as_str().filter(|s| !s.is_empty()))
                .unwrap_or("gov");
            let status = json!({
                "profile":name, "env":env, "baseUrl":base, "name":text(&me["name"]),
                "userCode":text(&me["userCode"]), "email":text(&me["externalEmailAddress"]), "ok":"true"
            });
            show(
                a,
                status,
                "PROFILE ENV BASE_URL NAME CODE EMAIL OK",
                "profile env baseUrl name userCode email ok",
            );
        }
        "cache clear" => {
            setup(a, &cfg, name)?;
            let dir = cache(name);
            if dir.try_exists()? {
                fs::remove_dir_all(dir)?
            }
            info(a, format!("cleared cache for \"{name}\""));
        }
        "doctor" => return doctor(a, file, &cfg, name).await,
        _ => return config(a, file, cfg, name),
    }
    Ok(())
}
fn config(a: &Args, file: &Path, mut cfg: V, name: &str) -> Result<()> {
    let p = &cfg["profiles"][name];
    let x = a.arg(0);
    if name.is_empty() {
        return Err(usage("no profile selected; pass --profile <name>"));
    }
    let keys = [
        "token",
        "env",
        "base_url",
        "file_url",
        "drive.default_drive_id",
        "mail.username",
        "mail.password",
        "mail.imap_host",
        "mail.imap_port",
        "mail.smtp_host",
        "mail.smtp_port",
    ];
    if a.name == "config set" {
        let raw = if a.arg(1) == "-" {
            line("", false)?
        } else {
            a.arg(1).into()
        };
        if x == "default_profile" {
            cfg[x] = json!(raw)
        } else if let Some(k) = x.strip_prefix("hooks.").filter(|k| {
            !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
        }) {
            cfg["hooks"][k] = json!(raw)
        } else {
            if !keys.contains(&x) {
                return Err(usage(format!(
                    "unknown key: {x} (default_profile, hooks.<name>, {})",
                    keys.join(", ")
                )));
            }
            if x == "env" {
                Config::preset("", &raw)?;
            }
            let value = if x.ends_with("_port") {
                json!(
                    raw.parse::<u16>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| usage(format!("{x} must be a positive integer")))?
                )
            } else {
                json!(raw)
            };
            let dest = x
                .split('.')
                .fold(&mut cfg["profiles"][name], |v, k| &mut v[k]);
            *dest = value
        }
        save(file, &cfg)?;
        info(a, format!("set {x}"));
    } else {
        let mut out = json!({"default_profile":text(&cfg["default_profile"])});
        for k in keys {
            let v = cell(k.split('.').fold(p, |v, k| &v[k]));
            if !v.is_empty() {
                out[k] = json!(v)
            }
        }
        if let Some(h) = cfg["hooks"].as_object() {
            for (k, v) in h {
                out[format!("hooks.{k}")] = v.clone()
            }
        }
        for (k, v) in out.as_object_mut().unwrap() {
            if k == "token" || k == "mail.password" || k.starts_with("hooks.") {
                let s: Vec<_> = text(v).chars().collect();
                *v = if s.len() >= 12 {
                    json!(format!(
                        "{}****{}",
                        s[..4].iter().collect::<String>(),
                        s[s.len() - 4..].iter().collect::<String>()
                    ))
                } else {
                    json!("****")
                };
            }
        }
        if x.is_empty() {
            let rows = out
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| vec![k.clone(), cell(v)])
                .collect();
            emit(a, out, "KEY VALUE", rows)
        } else if a.s("format") == "json" {
            println!("{:#}", json!({x:&out[x]}))
        } else {
            println!("{}", cell(&out[x]))
        }
    }
    Ok(())
}
fn login(a: &Args, file: &Path, mut cfg: V, name: &str) -> Result<()> {
    let p = &cfg["profiles"][name];
    let sso = a.name == "auth sso";
    let env = a
        .opt("env")
        .or_else(|| p["env"].as_str().filter(|s| sso && !s.is_empty()))
        .unwrap_or("gov");
    Config::preset("", env)?;
    let target = if sso && !name.is_empty() {
        name
    } else {
        a.opt("profile").unwrap_or(env)
    };
    let mut domain = None;
    let token = if sso {
        let raw = match p["domain"].as_str() {
            Some(s) => s.to_string(),
            None => line(
                &format!(
                    "Dooray domain (<domain>.{}dooray.com): ",
                    if env == "gov" { "gov-" } else { "" }
                ),
                false,
            )?,
        }
        .to_lowercase();
        let host = raw.trim_start_matches("https://").trim_end_matches('/');
        let d = host
            .strip_suffix(".gov-dooray.com")
            .or_else(|| host.strip_suffix(".dooray.com"))
            .unwrap_or(host);
        if d.is_empty() || !d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(usage(format!(
                "invalid Dooray domain: {raw} (the <domain> in https://<domain>.gov-dooray.com)"
            )));
        }
        domain = Some(d.to_string());
        let username = match a.opt("id") {
            Some(s) => s.to_owned(),
            None => line("SSO ID: ", false)?,
        };
        if username.is_empty() {
            return Err(auth("empty SSO ID"));
        }
        let password = line("SSO password: ", true)?;
        if password.trim().is_empty() {
            return Err(auth("empty password"));
        }
        let url = format!(
            "https://{d}.{}dooray.com",
            if env == "gov" { "gov-" } else { "" }
        );
        cell(&adapter(
            a,
            "sso",
            json!([url,{"username":username,"password":password},a.opt("token-name").unwrap_or("dooray-cli")]),
        )?)
    } else {
        line("Dooray API token: ", true)?
    };
    if token.trim().is_empty() {
        return Err(auth(if sso {
            "empty token returned from SSO"
        } else {
            "empty token"
        }));
    }
    let target = target.to_owned();
    let target = target.as_str();
    let env = env.to_owned();
    if text(&cfg["default_profile"]).is_empty() {
        cfg["default_profile"] = json!(target)
    }
    cfg["profiles"][target]["token"] = json!(token.trim());
    cfg["profiles"][target]["env"] = json!(env);
    if let Some(domain) = domain {
        cfg["profiles"][target]["domain"] = json!(domain)
    }
    save(file, &cfg)?;
    info(a, format!("saved profile \"{target}\" ({env})"));
    Ok(())
}
async fn doctor(a: &Args, file: &Path, cfg: &V, name: &str) -> Result<()> {
    let p = &cfg["profiles"][name];
    let mut checks = vec![];
    let mut add =
        |k: &str, ok: bool, detail: String| checks.push(json!({"check":k,"ok":ok,"detail":detail}));
    if file.exists() {
        add("config", true, file.display().to_string());
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            format!("{:04o}", file.metadata()?.permissions().mode() & 0o777)
        };
        #[cfg(not(unix))]
        let mode = String::from("ACL");
        let good = mode == "0600" || mode == "ACL";
        add(
            "permissions",
            good,
            if good {
                mode
            } else {
                format!("{mode} (run: chmod 600 {})", file.display())
            },
        );
        match setup(a, cfg, name) {
            Err(e) => add("profile", false, e.message),
            Ok(_) if text(&p["token"]).is_empty() => {
                add("profile", false, format!("{name} has no token"))
            }
            Ok(c) => {
                add(
                    "profile",
                    true,
                    format!(
                        "{name} ({}) {}",
                        a.opt("env").or_else(|| p["env"].as_str()).unwrap_or("gov"),
                        c.base_url
                    ),
                );
                match Client::new(c)?.me().await {
                    Ok(me) => add("api", true, format!("members/me ok: {}", text(&me["name"]))),
                    Err(e) => add("api", false, e.message),
                }
            }
        }
    } else {
        add(
            "config",
            false,
            format!("{} not found; run \"dooray auth login\"", file.display()),
        )
    }
    let failed = checks.iter().any(|v| v["ok"] != true);
    let rows = checks
        .iter()
        .map(|v| {
            vec![
                cell(&v["check"]),
                if v["ok"] == true { "ok" } else { "FAIL" }.into(),
                cell(&v["detail"]),
            ]
        })
        .collect();
    emit(a, V::Array(checks), "CHECK STATUS DETAIL", rows);
    if failed {
        return Err(general("doctor found problems"));
    }
    Ok(())
}
