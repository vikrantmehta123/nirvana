use clap::Parser;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::PathBuf,
    process::{Command, ExitCode},
};

#[derive(Parser, Clone)]
#[command(
    version,
    about = "Explore rustc representations of a single Cargo package"
)]
pub struct Cli {
    pub path: PathBuf,
    #[arg(long, conflicts_with = "bin")]
    pub lib: bool,
    #[arg(long)]
    pub bin: Option<String>,
    #[arg(long, short = 'F')]
    pub features: Option<String>,
    #[arg(long)]
    pub all_features: bool,
    #[arg(long)]
    pub no_default_features: bool,
    #[arg(long)]
    pub target: Option<String>,
    #[arg(long)]
    pub release: bool,
    /// Write snapshots for offline inspection instead of opening the terminal
    #[arg(long)]
    pub dump: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
pub struct Invocation {
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub vars: Vec<(String, String)>,
}

pub fn wrapper() -> ExitCode {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let file = env::var("RUSTVIZ_WRAPPER").unwrap();
    let flag = format!("--remap-path-prefix={file}=rustviz");
    if let Some(i) = args.iter().position(|s| s == &flag) {
        args.remove(i);
        let vars = env::vars()
            .filter(|(k, _)| k != "RUSTVIZ_WRAPPER" && k != "RUSTC_WRAPPER")
            .collect();
        let call = Invocation {
            args,
            cwd: env::current_dir().unwrap(),
            vars,
        };
        fs::write(file, serde_json::to_vec(&call).unwrap()).unwrap();
        ExitCode::SUCCESS
    } else {
        let s = Command::new(&args[0]).args(&args[1..]).status().unwrap();
        ExitCode::from(s.code().unwrap_or(1) as u8)
    }
}
pub fn prepare(cli: &Cli) -> io::Result<Invocation> {
    let dir = cli.path.canonicalize()?;
    let cargo = || {
        let mut c = Command::new(concat!(env!("SYSROOT"), "/bin/cargo"));
        c.current_dir(&dir)
            .env("RUSTC", concat!(env!("SYSROOT"), "/bin/rustc"))
            .env_remove("RUSTC_WORKSPACE_WRAPPER");
        c
    };
    let meta = cargo()
        .args(["metadata", "--format-version=1", "--no-deps"])
        .output()?;
    if !meta.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&meta.stderr)));
    }
    let m: serde_json::Value = serde_json::from_slice(&meta.stdout)?;
    let targets = m["packages"][0]["targets"]
        .as_array()
        .ok_or_else(|| io::Error::other("No package targets"))?;
    let temp = private_dir()?;
    let file = temp.path().join("call");
    let mut cmd = cargo();
    cmd.arg("rustc")
        .env("RUSTC_WRAPPER", env::current_exe()?)
        .env("RUSTVIZ_WRAPPER", &file);
    if let Some(bin) = &cli.bin {
        cmd.arg("--bin").arg(bin);
    } else if cli.lib
        || targets.iter().any(|t| {
            !matches!(
                t["kind"][0].as_str(),
                Some("bin" | "custom-build" | "test" | "bench" | "example")
            )
        })
    {
        cmd.arg("--lib");
    } else if let Some(bin) = targets.iter().find(|t| t["kind"][0] == "bin") {
        cmd.arg("--bin").arg(bin["name"].as_str().unwrap());
    } else {
        return Err(io::Error::other("No binary or library target"));
    }
    if let Some(f) = &cli.features {
        cmd.arg("--features").arg(f);
    }
    if let Some(t) = &cli.target {
        cmd.arg("--target").arg(t);
    }
    if cli.release {
        cmd.arg("--release");
    }
    if cli.all_features {
        cmd.arg("--all-features");
    }
    if cli.no_default_features {
        cmd.arg("--no-default-features");
    }
    let out = cmd
        .arg("--")
        .arg(format!("--remap-path-prefix={}=rustviz", file.display()))
        .output()?;
    if !file.exists() {
        return Err(io::Error::other(String::from_utf8_lossy(&out.stderr)));
    }
    let call: Invocation = serde_json::from_slice(&fs::read(file)?)?;
    Ok(call)
}

pub fn private_dir() -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.tempdir()
}
