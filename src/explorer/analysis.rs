//! Parse rustc's NLL snapshot. All point IDs, regions and edges in one body
//! come from the same invocation. Never join points across MIR passes.
use crate::Node;
use regex::Regex;
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
    process::Command,
    sync::LazyLock,
};

pub struct Analysis {
    pub trees: Vec<Result<Node, String>>,
    pub dumps: Vec<String>,
    pub bodies: Vec<Body>,
    pub diagnostics: String,
    pub failed: bool,
    pub error_line: Option<usize>,
}
#[derive(Default)]
pub struct Body {
    pub name: String,
    pub points: Vec<Point>,
    pub blocks: Vec<Block>,
    pub regions: Vec<Region>,
    pub locals: String,
    pub raw: String,
}
pub struct Block {
    pub id: String,
    pub first: usize,
    pub edges: Vec<(String, String)>,
    pub boolean: bool,
}
pub struct Point {
    pub id: String,
    pub block: usize,
    pub op: String,
    pub line: Option<usize>,
}
#[derive(Default)]
pub struct Region {
    pub id: String,
    pub loan: Option<(String, String)>,
    pub invalid: HashSet<String>,
    pub ranges: String,
    pub constraints: Vec<String>,
    intervals: BTreeMap<String, Vec<(usize, usize)>>,
}
impl Region {
    pub fn contains(&self, point: &Point) -> bool {
        let Some((block, n)) = point.id.trim_end_matches(']').split_once('[') else {
            return false;
        };
        let Ok(n) = n.parse::<usize>() else {
            return false;
        };
        self.intervals
            .get(block)
            .is_some_and(|ranges| ranges.iter().any(|&(a, b)| (a..=b).contains(&n)))
    }
}

static POINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ +(.+?)\s+// (bb\d+\[\d+\]): (.*)$").unwrap());
static RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(bb\d+)\[(\d+)(?:\.\.=(\d+))?\]").unwrap());
static EDGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\[|, )(?:(.+?): )?(bb\d+)\b").unwrap());

fn edges(op: &str) -> Vec<(String, String)> {
    let Some((_, targets)) = op.rsplit_once(" -> ") else {
        return vec![];
    };
    EDGE.captures_iter(targets.trim_start_matches('['))
        .map(|c| {
            (
                c.get(1).map_or("goto", |m| m.as_str()).to_string(),
                c[2].to_string(),
            )
        })
        .collect()
}

fn parse(raw: String, facts: &str) -> io::Result<Body> {
    let name = raw
        .lines()
        .next()
        .and_then(|s| s.split('`').nth(1))
        .ok_or_else(|| io::Error::other("Unrecognized rustc MIR header"))?
        .into();
    let mut body = Body {
        name,
        ..Default::default()
    };
    let mut regions = BTreeMap::<String, Region>::new();
    let mut locals = vec![];
    let mut booleans = HashSet::new();
    static BOOL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(_\d+): bool\b").unwrap());
    for line in raw.lines() {
        if let Some(data) = line.strip_prefix("| ") {
            if let Some((id, rest)) = data.split_once(" | U")
                && let Some((_, ranges)) = rest.split_once(" | {")
            {
                let region = regions.entry(id.into()).or_default();
                region.id = id.into();
                region.ranges = ranges.trim_end_matches('}').into();
                for c in RANGE.captures_iter(ranges) {
                    if let Ok(start) = c[2].parse() {
                        let end = c
                            .get(3)
                            .and_then(|n| n.as_str().parse().ok())
                            .unwrap_or(start);
                        region
                            .intervals
                            .entry(c[1].into())
                            .or_default()
                            .push((start, end));
                    }
                }
            } else if let Some((loan, rest)) = data.split_once(": issued at ")
                && let Some((point, id)) = rest.split_once(" in ")
                && let Some(region) = regions.get_mut(id)
            {
                region.loan = Some((loan.into(), point.into()));
            } else if let Some((a, rest)) = data.split_once(": ")
                && let Some((b, _)) = rest.split_once(" due to ")
            {
                for id in [a, b] {
                    if let Some(region) = regions.get_mut(id) {
                        region.constraints.push(data.into())
                    }
                }
            }
        } else if line.starts_with("fn ") || line.trim_start().starts_with("let ") {
            booleans.extend(BOOL.captures_iter(line).map(|c| c[1].to_string()));
        } else if let Some(local) = line.trim().strip_prefix("debug ") {
            locals.push(
                local
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .replace(" => ", "="),
            );
        } else if let Some(c) = POINT.captures(line) {
            let id = c[2].split('[').next().unwrap();
            if body.blocks.last().is_none_or(|b| b.id != id) {
                body.blocks.push(Block {
                    id: id.into(),
                    first: body.points.len(),
                    edges: vec![],
                    boolean: false,
                });
            }
            let source = c[3]
                .split_once(" at main.rs:")
                .and_then(|(_, loc)| loc.split(':').next()?.parse().ok());
            body.points.push(Point {
                id: c[2].into(),
                block: body.blocks.len() - 1,
                op: c[1].into(),
                line: source,
            });
        }
    }
    if body.blocks.is_empty() {
        return Err(io::Error::other(
            "No indexed MIR points. Check the nightly rustc version.",
        ));
    }
    for i in 0..body.blocks.len() {
        let end = body
            .blocks
            .get(i + 1)
            .map_or(body.points.len(), |b| b.first);
        let term = &body.points[end - 1].op;
        body.blocks[i].edges = edges(term);
        if let Some((operand, _)) = term
            .strip_prefix("switchInt(")
            .and_then(|s| s.split_once(')'))
        {
            let id = operand
                .trim_start_matches("move ")
                .trim_start_matches("copy ");
            body.blocks[i].boolean = booleans.contains(id);
        }
    }
    body.locals = locals.join("  ");
    body.regions = regions.into_values().collect();
    body.regions.sort_by_key(|r| {
        let key = r.loan.as_ref().map_or(&r.id, |(loan, _)| loan);
        (
            r.loan.is_none(),
            key.get(2..).and_then(|s| s.parse::<usize>().ok()),
        )
    });
    let mut by_loan: BTreeMap<_, _> = body
        .regions
        .iter_mut()
        .filter_map(|r| Some((r.loan.as_ref()?.0.as_str(), &mut r.invalid)))
        .collect();
    for line in facts.lines() {
        if let Some((point, loan)) = line.split_once('\t')
            && let Some(point) = point
                .strip_prefix("\"Start(")
                .and_then(|s| s.strip_suffix(")\""))
            && let Some(invalid) = by_loan.get_mut(loan.trim_matches('"'))
        {
            invalid.insert(point.into());
        }
    }
    body.raw = raw;
    Ok(body)
}

fn rustc(dir: &Path) -> Command {
    let mut cmd = Command::new("rustup");
    cmd.current_dir(dir).args([
        "run",
        "nightly",
        "rustc",
        "--edition=2024",
        "--crate-type=lib",
        "-Adead_code",
        "--color=never",
    ]);
    cmd
}

pub fn analyze(source: &str) -> io::Result<Analysis> {
    let tmp = tempfile::Builder::new().prefix("nirvana-").tempdir()?;
    let dir = tmp.path();
    fs::write(dir.join("main.rs"), source)?;
    let output = rustc(dir)
        .args([
            "--emit=metadata",
            "--error-format=json",
            "-Zdump-mir=nll",
            "-Zverbose-internals",
            "-Zmir-include-spans=yes",
            "-Znll-facts",
            "main.rs",
        ])
        .output()?;
    let mut diagnostics = String::new();
    let mut error_line = None;
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        if let Ok(d) = serde_json::from_str::<serde_json::Value>(line) {
            diagnostics.push_str(d["rendered"].as_str().unwrap_or(line));
            if d["level"] == "error" && error_line.is_none() {
                error_line = d["spans"]
                    .as_array()
                    .and_then(|s| {
                        s.iter()
                            .find(|v| v["is_primary"] == true && v["file_name"] == "main.rs")
                    })
                    .and_then(|s| s["line_start"].as_u64())
                    .map(|n| n as usize);
            }
        } else {
            diagnostics.push_str(line);
            diagnostics.push('\n');
        }
    }
    let mut bodies = vec![];
    if dir.join("mir_dump").is_dir() {
        for entry in fs::read_dir(dir.join("mir_dump"))? {
            let path = entry?.path();
            if !path.to_string_lossy().ends_with(".nll.0.mir") {
                continue;
            }
            let raw = fs::read_to_string(path)?;
            let name = raw
                .lines()
                .next()
                .and_then(|s| s.split('`').nth(1))
                .unwrap_or_default();
            let facts = dir
                .join("nll-facts")
                .join(name.replace("::", "-"))
                .join("loan_invalidated_at.facts");
            match parse(raw, &fs::read_to_string(facts).unwrap_or_default()) {
                Ok(body) => bodies.push(body),
                Err(e) => diagnostics.push_str(&format!("{e}\n")),
            }
        }
    }
    bodies.sort_by(|a, b| a.name.cmp(&b.name));
    let mut trees = vec![];
    let mut dumps = vec![];
    for (stage, flag) in [
        ("ast", "ast-tree"),
        ("expanded", "ast-tree,expanded"),
        ("hir", "hir-tree"),
        ("thir", "thir-tree"),
    ] {
        let out = rustc(dir)
            .arg(format!("-Zunpretty={flag}"))
            .arg("main.rs")
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        trees.push(if out.status.success() {
            Node::parse(stage, &text).map_err(|e| e.to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        });
        dumps.push(text);
    }
    Ok(Analysis {
        dumps,
        trees,
        bodies,
        failed: !output.status.success(),
        diagnostics,
        error_line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branch_and_cleanup_edges() {
        assert_eq!(
            edges("switchInt(move _3) -> [0: bb4, otherwise: bb3];"),
            [
                ("0".into(), "bb4".into()),
                ("otherwise".into(), "bb3".into())
            ]
        );
        assert_eq!(edges("drop(_2) -> [return: bb9, unwind: bb12];").len(), 2);
        assert_eq!(edges("goto -> bb10;"), [("goto".into(), "bb10".into())]);
        assert!(edges("return;").is_empty());
    }

    #[test]
    fn nll_points_include_terminators_and_sparse_ranges() {
        let b = parse(
            r"// MIR for `f` 0 nll
| '?12 | U0 | {bb0[0..=1], bb0[3], bb10[0]}
| bw3: issued at bb0[0] in '?12
    bb0: {
        _1 = &'?12 _2; // bb0[0]: scope 0 at main.rs:6:13: 6:15
        _3 = copy _1; // bb0[1]: scope 0 at main.rs:7:9: 7:10
        StorageDead(_1); // bb0[2]: scope 0 at main.rs:8:1: 8:2
        goto -> bb10; // bb0[3]: scope 0 at main.rs:8:1: 8:2
    }
    bb10: {
        return; // bb10[0]: scope 0 at main.rs:8:1: 8:2
    }
"
            .into(),
            "\"Start(bb0[3])\"\t\"bw3\"\n",
        )
        .unwrap();
        assert_eq!(b.points[0].line, Some(6));
        assert_eq!(b.blocks[1].first, 4);
        let r = &b.regions[0];
        assert!(r.invalid.contains("bb0[3]"));
        assert_eq!(
            b.points.iter().map(|p| r.contains(p)).collect::<Vec<_>>(),
            [true, true, false, true, true]
        );
    }
}
