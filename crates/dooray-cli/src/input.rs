use super::*;
use std::io::Read;
pub fn read(a: &mut Args) -> Result<()> {
    let mut stdin = false;
    if a.has("stdin") {
        a.options.insert("message".into(), vec!["-".into()]);
    }
    for k in ["body", "old", "new", "message"] {
        let file = format!("{k}-file");
        if !a.has(&file) && a.s(k) != "-" {
            continue;
        }
        if a.has(k) && a.has(&file) {
            return Err(usage(format!("use either --{k} or --{file}, not both")));
        }
        let mut data = String::new();
        if a.s(&file) == "-" || a.s(k) == "-" {
            if stdin {
                return Err(usage("only one of --old/--new can read stdin (-)"));
            }
            stdin = true;
            io::stdin().read_to_string(&mut data)?;
        } else {
            data = fs::read_to_string(a.s(&file)).map_err(|e| usage(format!("--{file}: {e}")))?
        }
        let s = data.trim_start_matches('\u{feff}');
        let s = s
            .strip_suffix("\r\n")
            .or_else(|| s.strip_suffix('\n'))
            .unwrap_or(s);
        if k == "new" && s.is_empty() {
            return Err(usage("empty replacement file or stdin"));
        }
        a.options.insert(k.into(), vec![s.to_owned()]);
    }
    if a.name.ends_with(" replace") && (!a.has("old") || !a.has("new")) {
        return Err(usage(
            "replace needs --old (or --old-file) and --new (or --new-file)",
        ));
    }
    Ok(())
}
pub fn edit(initial: &str, html: bool) -> Result<String> {
    let file = tempfile::Builder::new()
        .suffix(if html { ".html" } else { ".md" })
        .tempfile()?;
    fs::write(file.path(), initial)?;
    let editor = env::var("VISUAL")
        .or_else(|_| env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".into());
    let mut words = editor.split_whitespace();
    let status = std::process::Command::new(words.next().ok_or_else(|| usage("empty editor"))?)
        .args(words)
        .arg(file.path())
        .status()?;
    if !status.success() {
        return Err(general(format!("editor exited with status {status}")));
    }
    Ok(fs::read_to_string(file.path())?)
}
