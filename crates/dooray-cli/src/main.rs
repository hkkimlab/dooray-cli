use clap::{Arg, ArgAction, Command};
use dooray_core::*;
use serde_json::{Value as V, json};
use std::{
    env, fs,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
    process::ExitCode,
};
use unicode_width::UnicodeWidthStr;
#[derive(serde::Deserialize)]
struct Schema {
    name: String,
    help: String,
    aliases: Vec<String>,
    args: Vec<(String, bool, bool)>,
    opts: Vec<(String, String, bool, Option<String>)>,
    children: Vec<Schema>,
}
impl Schema {
    fn command(self) -> Command {
        let root = self.name == "dooray";
        let mut c = Command::new(self.name.clone())
            .hide(self.name.starts_with("__"))
            .override_help(self.help)
            .aliases(self.aliases);
        if root {
            c = c
                .version(env!("CARGO_PKG_VERSION"))
                .disable_version_flag(true)
                .arg(
                    Arg::new("version")
                        .short('v')
                        .long("version")
                        .action(ArgAction::Version),
                )
        }
        for (i, (name, required, many)) in self.args.into_iter().enumerate() {
            let mut a = Arg::new(format!("arg{i}"))
                .value_name(name)
                .required(required);
            if many {
                a = a.num_args(1..)
            }
            c = c.arg(a)
        }
        for (flags, desc, required, default) in self.opts {
            let long = flags
                .split("--")
                .nth(1)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .to_string();
            let mut a = Arg::new(long.clone())
                .long(long)
                .help(desc)
                .required(required)
                .global(root);
            if flags.contains(", ") {
                a = a.short(flags.chars().nth(1).unwrap())
            }
            if flags.contains('<') {
                a = a
                    .action(ArgAction::Append)
                    .allow_hyphen_values(true)
                    .value_name(
                        flags
                            .split_once('<')
                            .unwrap()
                            .1
                            .trim_end_matches('>')
                            .to_string(),
                    );
                if let Some(v) = default {
                    a = a.default_value(v)
                }
            } else {
                a = a.action(ArgAction::SetTrue)
            }
            c = c.arg(a);
        }
        if !self.children.is_empty() {
            c = c.subcommand_required(true).arg_required_else_help(true)
        }
        c.subcommands(self.children.into_iter().map(Self::command))
    }
}
// Reconstruct only positional values for Commander's excess-argument diagnostic.
fn excess() -> Option<(String, usize, Vec<String>)> {
    let schema: Schema = serde_json::from_str(include_str!("../commands.json")).ok()?;
    let mut cmd = &schema;
    let mut args = env::args().skip(1);
    let mut values = vec![];
    while let Some(word) = args.next() {
        if word == "--" {
            values.extend(args);
            break;
        }
        if word.starts_with('-') {
            if cmd.opts.iter().chain(&schema.opts).any(|o| {
                o.0.contains('<')
                    && o.0
                        .split_whitespace()
                        .any(|s| s.trim_end_matches(',') == word)
            }) {
                args.next();
            }
        } else if cmd.children.is_empty() {
            values.push(word)
        } else {
            cmd = cmd
                .children
                .iter()
                .find(|s| s.name == word || s.aliases.contains(&word))?;
        }
    }
    (values.len() > cmd.args.len()).then(|| (cmd.name.clone(), cmd.args.len(), values))
}
fn parse() -> Args {
    let schema: Schema = serde_json::from_str(include_str!("../commands.json")).unwrap();
    let cmd = schema.command();
    let matches = cmd.try_get_matches().unwrap_or_else(|e| {
        use clap::error::{ContextKind, ErrorKind};
        use clap::error::ContextValue;
        if e.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
            eprintln!("{}", e.to_string().trim_end_matches('\n'));
            std::process::exit(0);
        }
        let fail = |message: String| -> ! {
            eprintln!("error: {message}");
            std::process::exit(2);
        };
        if let Some(value) = e.get(ContextKind::InvalidSubcommand) {
            fail(format!("unknown command '{value}'"));
        }
        match (e.kind(),e.get(ContextKind::InvalidArg)){
            (ErrorKind::MissingRequiredArgument,Some(ContextValue::Strings(args))) => {
                if let Some(flag)=args.iter().find(|s|s.starts_with('-')) {
                    fail(format!("required option '{flag}' not specified"));
                }
                let name=args[0].trim_matches(['<','>']).trim_end_matches("...");
                fail(format!("missing required argument '{name}'"));
            }
            (ErrorKind::InvalidValue,Some(flag)) => fail(format!("option '{flag}' argument missing")),
            (ErrorKind::UnknownArgument,Some(value)) => {
                if value.to_string().starts_with('-'){
                    fail(format!("unknown option '{value}'"));
                }
                if let Some((cmd,expected,values))=excess(){
                    let suffix=if expected==1{""}else{"s"};
                    fail(format!("too many arguments for '{cmd}'. Expected {expected} argument{suffix} but got {}: {}.",values.len(),values.join(", ")));
                }
            }
            _=>()
        }
        e.exit()
    });
    let mut m = &matches;
    let mut path = vec![];
    while let Some((s, next)) = m.subcommand() {
        path.push(s);
        m = next
    }
    let mut args = Args {
        name: path.join(" "),
        ..Default::default()
    };
    for id in m.ids() {
        let k = id.as_str();
        if let Ok(Some(v)) = m.try_get_many::<String>(k) {
            let vals: Vec<_> = v.cloned().collect();
            if !k.starts_with("arg") {
                args.options.insert(k.into(), vals);
            }
        } else if m.get_flag(k) {
            args.options.insert(k.into(), vec!["true".into()]);
        }
    }
    for i in 0..m.ids().count() {
        if let Ok(Some(v)) = m.try_get_many::<String>(&format!("arg{i}")) {
            args.values.extend(v.cloned())
        }
    }
    if let Some(limit) = args.opt("limit")
        && limit.parse::<usize>().is_err()
    {
        eprintln!(
            "error: option '--limit <n>' argument '{limit}' is invalid. must be a non-negative integer"
        );
        std::process::exit(2);
    }
    args
}
fn emit(a: &Args, v: V, columns: &str, rows: Vec<Vec<String>>) {
    if a.s("format") == "json" {
        println!("{v:#}");
        return;
    }
    let mut all = vec![columns.split(' ').map(String::from).collect::<Vec<_>>()];
    all.extend(rows);
    let widths: Vec<_> = (0..all[0].len())
        .map(|i| {
            all.iter()
                .filter_map(|r| r.get(i))
                .map(|s| s.width())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in all {
        if a.s("format") == "csv" {
            println!(
                "{}",
                row.into_iter()
                    .map(|s| if s.contains(['"', ',', '\n', '\r']) {
                        format!("\"{}\"", s.replace('"', "\"\""))
                    } else {
                        s
                    })
                    .collect::<Vec<_>>()
                    .join(",")
            )
        } else {
            let mut line = String::new();
            for (s, w) in row.iter().zip(&widths) {
                line.push_str(s);
                line.push_str(&" ".repeat(w + 2 - s.width()))
            }
            println!("{}", line.trim_end())
        }
    }
}
fn show(a: &Args, v: V, cols: &str, keys: &str) {
    let rows = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(&v))
        .iter()
        .map(|r| {
            keys.split_whitespace()
                .map(|key| cell(key.split('.').fold(r, |v, k| &v[k])))
                .collect()
        })
        .collect();
    emit(a, v, cols, rows)
}
fn home(kind: &str) -> PathBuf {
    env::var_os(format!("XDG_{}_HOME", kind.to_uppercase()))
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| env::home_dir().unwrap_or_default().join(format!(".{kind}")))
        .join("dooray")
}
fn load(file: &Path) -> Result<V> {
    if !file.try_exists()? {
        return Ok(json!({"profiles":{}}));
    }
    let mut cfg: V = serde_yaml::from_str(&fs::read_to_string(file)?)
        .map_err(|_| general("parse config: invalid YAML"))?;
    if cfg.is_null() {
        cfg = json!({})
    }
    if !cfg.is_object() {
        return Err(general("parse config: top level must be a mapping"));
    }
    if cfg["profiles"].is_null() {
        cfg["profiles"] = json!({})
    }
    if !cfg["profiles"]
        .as_object()
        .is_some_and(|m| m.values().all(|v| v.is_object() || v.is_null()))
    {
        return Err(general(
            "parse config: profiles must be a mapping of profile names",
        ));
    }
    Ok(cfg)
}
fn setup(a: &Args, cfg: &V, name: &str) -> Result<Config> {
    let p = &cfg["profiles"][name];
    if p.is_null() {
        return Err(auth(if cfg["profiles"] == json!({}) {
            "no profile configured; run \"dooray auth login\" first".into()
        } else {
            format!("unknown profile: {name}")
        }));
    }
    let mut c = Config::preset(text(&p["token"]), a.opt("env").unwrap_or(text(&p["env"])))?;
    if !a.has("env") {
        if let Some(s) = p["base_url"].as_str().filter(|s| !s.is_empty()) {
            c.base_url = s.into()
        }
        if let Some(s) = p["file_url"].as_str().filter(|s| !s.is_empty()) {
            c.file_url = s.into()
        }
    }
    c.cache_dir = Some(settings::cache(name));
    if a.has("debug") {
        c.trace = Some(|s| eprintln!("[debug] {s}"))
    }
    Ok(c)
}
mod content;
mod drive;
mod input;
mod mail;
mod messenger;
fn details(a: &Args, keys: &str, vals: Vec<String>) {
    emit(
        a,
        V::Null,
        "FIELD VALUE",
        keys.split_whitespace()
            .zip(vals)
            .map(|(k, v)| vec![k.into(), v])
            .collect(),
    )
}
mod project;
mod schedule;
fn items(v: &V) -> &[V] {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(v))
}
fn yes(v: &V) -> String {
    match v.as_bool() {
        Some(true) => "yes",
        Some(false) => "no",
        None => "",
    }
    .into()
}
mod settings;
fn info(a: &Args, s: impl AsRef<str>) {
    if !a.has("quiet") {
        eprintln!("{}", s.as_ref())
    }
}
fn line(prompt: &str, secret: bool) -> Result<String> {
    eprint!("{prompt}");
    if secret && io::stdin().is_terminal() {
        return Ok(rpassword::read_password()?);
    }
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    Ok(if secret {
        s.trim_end_matches(['\r', '\n'])
    } else {
        s.trim()
    }
    .into())
}
fn confirm(a: &Args) -> Result<bool> {
    let cmd = a.name.as_str();
    let needed = cmd.ends_with(" delete")
        || matches!(
            cmd,
            "drive rm"
                | "reservation cancel"
                | "project member remove"
                | "messenger channel leave"
                | "mail logout"
        )
        || a.has("delete") && !a.has("dry-run")
        || cmd == "calendar members" && (a.has("member") || a.has("group"))
        || cmd == "wiki page referrers" && a.has("set");
    if !needed || a.has("yes") {
        return Ok(true);
    }
    let x = a.arg(0);
    let y = a.arg(1);
    let question = match cmd {
        "drive rm" => format!(
            "{}: {x}?",
            if a.has("permanent") {
                "permanently delete"
            } else {
                "move to trash"
            }
        ),
        "drive pull" => {
            format!("pull --delete removes files under {y} that are not on the drive. Continue?")
        }
        "drive push" => {
            format!("push --delete moves remote files missing from {x} to the trash. Continue?")
        }
        "drive link delete" => format!("delete shared link {y}?"),
        "calendar delete" => format!("delete calendar {x}?"),
        "calendar event delete" => format!("delete event {x} ({})?", a.s("delete-type")),
        "calendar members" => format!("replace all sharing members of calendar {x}?"),
        "reservation cancel" => format!("cancel reservation {x}?"),
        "wiki page delete" => format!("delete wiki page {x}?"),
        "wiki page referrers" => format!("replace all referrers of page {x}?"),
        "post comment delete" | "wiki page comment delete" => format!("delete comment {y}?"),
        "wiki page file delete" => format!("delete page file {y}?"),
        "post file delete" => format!("delete attachment {y}?"),
        "project member remove" => format!("remove {x} from project {}?", a.s("project")),
        "messenger channel leave" => format!("leave channel {x}?"),
        "messenger delete" => format!("delete message {y}?"),
        "incoming-hook delete" => format!("delete incoming hook {x}?"),
        "mail logout" => "remove the stored mail account and password?".to_owned(),
        _ => format!(
            "delete {} {x}?",
            cmd.split_whitespace().nth(1).unwrap_or(cmd)
        ),
    };
    ask(a, &question)
}
fn ask(a: &Args, question: &str) -> Result<bool> {
    if !io::stdin().is_terminal() {
        return Err(usage(format!(
            "{question} — not a terminal; pass --yes to confirm"
        )));
    }
    if matches!(
        line(&format!("{question} [y/N] "), false)?
            .to_lowercase()
            .as_str(),
        "yes" | "y"
    ) {
        return Ok(true);
    }
    info(a, "cancelled");
    Ok(false)
}
async fn run(a: &Args) -> Result<()> {
    if !matches!(a.s("format"), "json" | "table" | "csv") {
        return Err(usage(format!(
            "invalid format: {} (table|json|csv)",
            a.s("format")
        )));
    }
    if !confirm(a)? {
        return Ok(());
    }
    if a.name == "completion" {
        return settings::completion(a);
    }
    let file = home("config").join("config.yaml");
    let cfg = load(&file)?;
    let name = a
        .opt("profile")
        .map(str::to_owned)
        .or_else(|| env::var("DOORAY_PROFILE").ok())
        .unwrap_or_else(|| cell(&cfg["default_profile"]));
    if a.name.starts_with("mail ") {
        return mail::execute(a, &file, cfg, &name);
    }
    if matches!(
        a.name.split_whitespace().next(),
        Some("auth" | "config" | "cache" | "doctor")
    ) {
        return settings::execute(a, &file, cfg, &name).await;
    }
    let p = &cfg["profiles"][&name];
    let c = Client::new(setup(a, &cfg, &name)?)?;
    match a.name.as_str() {
        cmd if cmd.starts_with("drive ") => {
            return drive::execute(a, &c, text(&p["drive"]["default_drive_id"])).await;
        }
        cmd if cmd.starts_with("calendar ") || cmd.starts_with("reservation ") => {
            schedule::render(a, c.schedule(a).await?)
        }
        cmd if cmd.starts_with("project ") => project::render(a, c.project(a).await?),
        cmd if cmd.starts_with("messenger ") => {
            messenger::render(a, c.messenger(a, &cfg["hooks"], |s| info(a, s)).await?)
        }
        cmd if cmd.starts_with("post ") => content::render(a, c.post(a, input::edit).await?),
        cmd if cmd.starts_with("wiki ") => content::render(a, c.wiki(a, input::edit).await?),
        _ => project::misc(a, &c).await?,
    }
    Ok(())
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let raw: Vec<_> = env::args().collect();
    if raw.len() == 2 && matches!(raw[1].as_str(), "-v" | "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if raw.get(1).is_some_and(|s| s == "__complete") {
        settings::candidates(&raw[2..]);
        return ExitCode::SUCCESS;
    }
    let mut a = parse();
    match async {
        input::read(&mut a)?;
        run(&a).await
    }
    .await
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let code = match e.kind {
                Kind::General => 1,
                Kind::Usage => 2,
                Kind::Auth => 3,
                Kind::Missing => 4,
                Kind::Api => 5,
            };
            eprintln!("error: {e}");
            if a.s("format") == "json" {
                println!(
                    "{:#}",
                    json!({"error":{"code":code,"message":e.message,"apiCode":e.api_code}})
                )
            }
            ExitCode::from(code)
        }
    }
}
