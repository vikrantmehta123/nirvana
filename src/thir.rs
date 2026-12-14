//! Both the nightly pretty printer and our early compiler callback use
//! rustc's thir_tree printer. Keep its format separate from the AST reader.
use crate::Node;
use std::{collections::HashMap, io, iter::Peekable, str::Lines};

// Leave the stable CLI independent of rustc_private. The fallback uses the
// same nightly for building the helper, loading its libraries and reading Rust.
pub fn early_dump(stage: &str, path: &std::path::Path) -> io::Result<std::process::Output> {
    use std::{fs, process::Command};

    let sysroot = Command::new("rustup")
        .args(["run", "nightly", "rustc", "--print", "sysroot"])
        .output()?;
    let sysroot = String::from_utf8_lossy(&sysroot.stdout);
    let sysroot = sysroot.trim();
    let dir = crate::Scratch::new("thir")?;
    let source = dir.0.path().join("thir_driver.rs");
    let driver = dir.0.path().join("thir_driver");
    fs::write(&source, include_str!("thir_driver.rs"))?;
    let build = Command::new("rustup")
        .args(["run", "nightly", "rustc", "--edition=2024", "-L"])
        .arg(std::path::Path::new(sysroot).join("lib"))
        .arg(source)
        .arg("-o")
        .arg(&driver)
        .output()?;
    if !build.status.success() {
        return Ok(build);
    }
    Command::new("rustup")
        .args(["run", "nightly"])
        .arg(driver)
        .arg(stage)
        .args([
            "--sysroot",
            sysroot,
            "--edition=2024",
            "-Zno-steal-thir",
            "--",
        ])
        .arg(path)
        .output()
}

pub fn parse(dump: &str) -> io::Result<Node> {
    let mut root = Node::new("Crate (THIR)");
    let mut lines = dump.lines().peekable();
    let mut names = HashMap::new();
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let name = line
            .strip_prefix("DefId(")
            .and_then(|s| s.strip_suffix("):"))
            .and_then(|s| s.split_once("]::"))
            .ok_or_else(|| io::Error::other("unexpected THIR header from nightly rustc"))?
            .1;
        let mut body = Node::new(name);
        body.offset = crate::offset(dump, line);
        while let Some(line) = lines.next_if(|s| !s.starts_with("DefId(")) {
            if matches!(line.trim(), "Param {" | "Expr {") {
                body.children
                    .push(read_node(dump, line, &mut lines, &mut names));
            }
        }
        root.children.push(body);
    }
    Ok(root)
}

impl Node {
    fn new(label: &str) -> Self {
        Self {
            offset: 0,
            label: label.into(),
            owner: String::new(),
            children: vec![],
        }
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn read_node<'a>(
    dump: &str,
    header: &str,
    lines: &mut Peekable<Lines<'a>>,
    names: &mut HashMap<&'a str, &'a str>,
) -> Node {
    let depth = indent(header);
    let mut node = Node::new(header.trim_end_matches(" {").trim());
    node.offset = crate::offset(dump, header);
    let mut binding = None;
    while let Some(line) = lines.next_if(|s| s.trim().is_empty() || indent(s) > depth) {
        let field = line.trim();
        if matches!(field, "Expr {" | "Pat {" | "Stmt {" | "Arm {" | "Param {") {
            node.children.push(read_node(dump, line, lines, names));
        } else if let Some(ty) = field.strip_prefix("ty: ")
            && node.owner.is_empty()
        {
            // Calls also contain the callee's type. The first type is the result.
            node.owner = format!(" : {ty}");
        } else if let Some(kind) = field.strip_prefix("kind:") {
            let variant = match kind.trim() {
                "" | "PatKind {" => lines.next().unwrap_or_default().trim(),
                other => other,
            };
            node.label = variant
                .split([' ', '(', '{'])
                .next()
                .unwrap_or_default()
                .to_string();
            if let Some((_, value)) = variant.split_once("node: ")
                && let Some((value, _)) = value.rsplit_once(", span: ")
            {
                node.label = format!("Literal {value}");
            }
        } else if let Some(name) = field.strip_prefix("name: ") {
            let name = name.trim_matches('"');
            node.label.push_str(&format!(" {name}"));
            binding = Some(name);
        } else if let Some(id) = field.strip_prefix("var: ")
            && let Some(name) = binding
        {
            names.insert(id, name);
        } else if let Some(id) = field.strip_prefix("id: ")
            && let Some(name) = names.get(id)
        {
            node.label.push_str(&format!(" {name}"));
        } else if let Some(op) = field
            .strip_prefix("op: ")
            .or_else(|| field.strip_prefix("borrow_kind: "))
        {
            node.label.push_str(&format!(" {op}"));
        }
    }
    // Scope wrappers duplicate the enclosed expression's type at nearly every level.
    if node.label == "Scope" && node.children.len() == 1 {
        return node.children.remove(0);
    }
    node
}
