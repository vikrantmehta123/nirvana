//! rustc's printable MIR and its corresponding Graphviz representation.
//! Interactive borrow checking uses the earlier NLL snapshot instead.
use std::{
    io::{self, Write},
    path::Path,
    process::{Command, ExitCode, Stdio},
};

pub fn run(path: &Path, format: &str) -> io::Result<ExitCode> {
    let flag = if format == "text" {
        "-Zunpretty=mir"
    } else {
        "-Zunpretty=mir-cfg"
    };
    let mut rustc = Command::new("rustup");
    rustc
        .args([
            "run",
            "nightly",
            "rustc",
            "--edition=2024",
            "--crate-type=lib",
            "-Adead_code",
            flag,
            "--",
        ])
        .arg(path);
    let success = if format == "svg" {
        let output = rustc
            .stdin(Stdio::inherit())
            .stderr(Stdio::inherit())
            .output()?;
        if !output.status.success() {
            return Ok(ExitCode::FAILURE);
        }
        // Use a file to avoid blocking on a full pipe for large graphs.
        let mut file = tempfile::NamedTempFile::new()?;
        file.write_all(&output.stdout)?;
        Command::new("dot")
            .arg("-Tsvg")
            .arg(file.path())
            .status()
            .map_err(|e| io::Error::other(format!("MIR SVG needs Graphviz (dot): {e}")))?
            .success()
    } else {
        rustc.status()?.success()
    };
    Ok(if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
