//! Read rustc's borrow-check dumps even when the program fails borrow checking.
use crate::Node;
use std::process::{Command, ExitCode};
use std::{fs, io, path::Path};

// Keep the source and dumps inert. Only the bundled viewer is executable.
fn embed(kind: &str, value: &str) {
    let text = value.replace('&', "&amp;").replace('<', "&lt;");
    println!(r#"<pre hidden class="{kind}">{text}</pre>"#);
}

// Pretty printing can fail after borrow checking even when the MIR dumps
// below exist. Never substitute a modified program for a missing stage.
fn earlier_stages(path: &Path) -> io::Result<()> {
    for stage in ["ast", "expanded", "hir", "typed", "thir"] {
        let output = crate::dump_stage(stage, path)?;
        if !output.status.success() {
            embed(stage, &String::from_utf8_lossy(&output.stderr));
            continue;
        }
        let dump = String::from_utf8_lossy(&output.stdout);
        embed(stage, &dump);
        if matches!(stage, "ast" | "expanded" | "hir" | "thir") {
            let mut svg = Vec::new();
            Node::parse(stage, &dump)?.svg(&mut svg)?;
            embed(&format!("{stage}-tree"), &String::from_utf8_lossy(&svg));
        }
    }
    Ok(())
}

pub fn run(path: &Path, html: bool) -> io::Result<ExitCode> {
    let source = fs::read_to_string(path)?;
    let dumps = crate::Scratch::new("regions")?;
    let facts = dumps.0.path().join("facts");
    let compiler = || {
        let mut cmd = Command::new("rustup");
        cmd.args([
            "run",
            "nightly",
            "rustc",
            "--edition=2024",
            "--emit=metadata",
            "-o",
        ])
        .arg(dumps.0.path().join("out.rmeta"))
        .arg("-Zmir-include-spans=yes")
        .arg(format!("-Zdump-mir-dir={}", dumps.0.path().display()));
        cmd
    };
    // Verbose types reveal region IDs but make the CFG labels very wide.
    // Render the graph separately and keep renumbering and NLL in one run.
    if html {
        compiler()
            .args(["-Zdump-mir=built|analysis", "-Zdump-mir-graphviz", "--"])
            .arg(path)
            .output()?;
    }
    let output = compiler()
        .args([
            "-Zdump-mir=renumber|nll",
            "-Zverbose-internals",
            "-Znll-facts",
        ])
        .arg(format!("-Znll-facts-dir={}", facts.display()))
        .arg(if html {
            "--error-format=json"
        } else {
            "--error-format=human"
        })
        .arg("--")
        .arg(path)
        .output()?;

    let mut files = Vec::new();
    for entry in fs::read_dir(dumps.0.path())? {
        let file = entry?.path();
        if file.extension().is_some_and(|ext| ext == "mir") {
            files.push(file);
        }
    }
    files.sort();
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    if !html || files.is_empty() {
        eprint!("{diagnostics}");
    }
    if files.is_empty() {
        eprintln!("No MIR was emitted. Check the input and nightly toolchain.");
        return Ok(ExitCode::FAILURE);
    }

    if html {
        let (head, viewer) = include_str!("regions.html")
            .split_once("<!-- dumps -->")
            .unwrap();
        println!("{head}");
        embed("source", &source);
        embed("file", &path.to_string_lossy());
        embed("diagnostics", &diagnostics);
        earlier_stages(path)?;
        for file in files {
            let mir = fs::read_to_string(&file)?;
            let filename = file.to_string_lossy();
            let snapshot = if filename.ends_with(".built.after.mir") {
                "built"
            } else if filename.ends_with(".analysis.after.mir") {
                "analysis"
            } else if filename.ends_with(".renumber.0.mir") {
                "renumber"
            } else {
                "mir"
            };
            if snapshot != "mir" {
                embed(snapshot, &mir);
                // The text view works without a local Graphviz installation.
                if matches!(snapshot, "built" | "analysis")
                    && let Ok(graph) = Command::new("dot")
                        .arg("-Tsvg")
                        .arg(file.with_extension("dot"))
                        .output()
                    && graph.status.success()
                {
                    embed("cfg", &String::from_utf8_lossy(&graph.stdout));
                }
                continue;
            }
            // rustc names fact directories after the definition path.
            let name = mir
                .split('`')
                .nth(1)
                .ok_or_else(|| io::Error::other("Unknown MIR header"))?;
            let invalidations = facts
                .join(name.replace("::", "-"))
                .join("loan_invalidated_at.facts");
            embed("mir", &mir);
            embed(
                "invalidations",
                &fs::read_to_string(invalidations).unwrap_or_default(),
            );
        }
        println!("{viewer}");
    } else {
        for file in files {
            if !file.to_string_lossy().ends_with(".nll.0.mir") {
                continue;
            }
            let mir = fs::read_to_string(file)?;
            println!("{}", mir.lines().next().unwrap_or_default());
            for loan in mir.lines().filter(|l| l.starts_with("| bw")) {
                println!("{loan}");
                if let Some((_, region)) = loan.split_once(" in ")
                    && let Some(values) = mir
                        .lines()
                        .find(|l| l.starts_with(&format!("| {region} | U")))
                {
                    println!("{values}");
                }
            }
        }
    }
    // A diagnostic is a result the viewer can display, even for rejected code.
    Ok(ExitCode::SUCCESS)
}
