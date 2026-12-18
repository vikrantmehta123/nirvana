use crate::{
    cargo::{self, Cli},
    model::Arena,
};
use std::{env, fs, io, path::Path, process::Command, sync::mpsc};
pub const TABS: [(&str, &str); 8] = [
    ("Source", "normal"),
    ("Expanded", "expanded"),
    ("AST", "ast-tree"),
    ("HIR", "hir"),
    ("Typed", "hir,typed"),
    ("THIR", "thir-tree"),
    ("MIR", "mir"),
    ("CFG", "mir-cfg"),
];

const DUMP_MODES: [&str; 15] = [
    "normal",
    "expanded",
    "expanded,identified",
    "expanded,hygiene",
    "ast-tree",
    "ast-tree,expanded",
    "hir",
    "hir,identified",
    "hir,typed",
    "hir-tree",
    "thir-tree",
    "thir-flat",
    "mir",
    "stable-mir",
    "mir-cfg",
];
pub enum Event {
    Progress(String),
    Data(&'static str, Arena),
    Text(usize, Vec<String>),
    Diagnostic(String),
    Done,
}
fn command(call: &cargo::Invocation, exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(&call.cwd)
        .envs(call.vars.iter().cloned())
        .env_remove("CARGO_MAKEFLAGS")
        .env_remove("MAKEFLAGS")
        .env("RUST_MIN_STACK", "67108864");
    let mut args = call.args[1..].iter().peekable();
    while let Some(s) = args.next() {
        if s == "--out-dir"
            || s == "-o"
            || (s == "-C" && args.peek().is_some_and(|v| v.starts_with("incremental=")))
        {
            args.next();
            continue;
        }
        if [
            "--emit=",
            "--error-format=",
            "--json=",
            "-Cincremental=",
            "--color=",
        ]
        .iter()
        .any(|p| s.starts_with(p))
        {
            continue;
        }
        cmd.arg(s);
    }
    if !call.args.iter().any(|s| s.starts_with("--sysroot")) {
        cmd.arg(format!("--sysroot={}", env!("SYSROOT")));
    }
    cmd.arg("--color=never");
    cmd
}
fn extract(cli: &Cli, dir: &Path, send: &impl Fn(Event) -> io::Result<()>) -> io::Result<()> {
    send(Event::Progress(
        "Cargo • resolving target and dependencies".into(),
    ))?;
    let call = cargo::prepare(cli)?;
    let scratch = cargo::private_dir()?;
    send(Event::Progress(
        "rustc • parsing, lowering and analysis".into(),
    ))?;
    let out = command(&call, &env::current_exe()?)
        .env("RUSTVIZ_CAPTURE", dir)
        .arg("--emit=metadata")
        .arg("--out-dir")
        .arg(scratch.path())
        .output()?;
    let diagnostics = String::from_utf8_lossy(&out.stderr).into_owned();
    if !diagnostics.is_empty() {
        fs::write(dir.join("diagnostics.txt"), &diagnostics)?;
        send(Event::Diagnostic(diagnostics))?;
    }
    for name in [
        "ast-tree",
        "ast-tree,expanded",
        "hir-tree",
        "hir,typed",
        "thir-flat",
        "mir",
        "built",
        "analysis",
        "stable-mir",
    ] {
        let p = dir.join(name);
        if p.exists() && cli.dump.is_none() && !matches!(name, "ast-tree,expanded" | "stable-mir") {
            send(Event::Progress(format!("Indexing {name}")))?;
            let a: Arena = serde_json::from_slice(&fs::read(p)?)?;
            send(Event::Data(name, a))?;
        }
    }
    for mode in DUMP_MODES {
        let tab = TABS.iter().position(|&(_, printer)| printer == mode);
        if cli.dump.is_none() && tab.is_none() {
            continue;
        }
        send(Event::Progress(format!("Printing {mode}")))?;
        let result = command(&call, Path::new(&call.args[0]))
            .arg(format!("-Zunpretty={mode}"))
            .arg("--out-dir")
            .arg(scratch.path())
            .output()?;
        let text = if result.status.success() {
            result.stdout
        } else {
            result.stderr
        };
        if cli.dump.is_some() {
            fs::write(dir.join(format!("{mode}.txt")), text)?
        } else {
            send(Event::Text(
                tab.expect("interactive printer has a tab"),
                String::from_utf8_lossy(&text)
                    .lines()
                    .map(str::to_owned)
                    .collect(),
            ))?
        }
    }
    if !out.status.success() {
        return Err(io::Error::other(
            "Compilation failed • earlier snapshots retained",
        ));
    }
    Ok(())
}
pub fn start(cli: Cli) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let send = |e| tx.send(e).map_err(|_| io::Error::other("UI closed"));
        let result = cargo::private_dir().and_then(|dir| extract(&cli, dir.path(), &send));
        if let Err(e) = result {
            let _ = send(Event::Diagnostic(e.to_string()));
        }
        let _ = send(Event::Done);
    });
    rx
}
pub fn dump(cli: &Cli, path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let path = path.canonicalize()?;
    if path.read_dir()?.next().is_some() {
        return Err(io::Error::other("Choose an empty dump directory"));
    }
    extract(cli, &path, &|e| {
        if let Event::Progress(s) | Event::Diagnostic(s) = e {
            eprintln!("{s}")
        }
        Ok(())
    })
}
