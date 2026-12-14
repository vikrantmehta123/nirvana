mod explorer;
mod labels;
mod mir;
mod regions;
mod thir;
use std::io::{self, IsTerminal, Write};
use std::process::{Command, ExitCode, Stdio};
use std::{env, iter::Peekable, str::Lines};

const HELP: &str = "nirvana — explore Rust lifetimes and compiler representations

Usage: nirvana [--explore [file.rs]]    Interactive lifetime explorer
       nirvana [--stage ast|expanded|hir|thir|mir] [--svg | --dot] <file.rs>
       nirvana --stage regions [--html] <file.rs>
       nirvana --stage regions --html examples/choose.rs > regions.html
       nirvana --stage hir --svg input.rs > hir.svg
       nirvana --stage expanded --dot input.rs > expanded.dot

A bare file prints its parsed AST. No arguments starts the tour. Use - for standard input.
Requires rustup and nightly Rust. Parses Rust 2024.
THIR for borrow-check failures requires nightly rustc-dev and a file path.";

// Each compiler invocation owns its temporary files, including on errors.
struct Scratch(tempfile::TempDir);

impl Scratch {
    fn new(name: &str) -> io::Result<Self> {
        let path = tempfile::Builder::new()
            .prefix(&format!("nirvana-{name}-"))
            .tempdir()?;
        Ok(Self(path))
    }
}

fn dump_stage(stage: &str, path: &std::path::Path) -> io::Result<std::process::Output> {
    let flag = match stage {
        "expanded" => "-Zunpretty=ast-tree,expanded",
        "hir" => "-Zunpretty=hir-tree",
        "typed" => "-Zunpretty=hir,typed",
        "thir" => "-Zunpretty=thir-tree",
        _ => "-Zunpretty=ast-tree",
    };
    let output = Command::new("rustup")
        .args(["run", "nightly", "rustc", "--edition=2024", flag, "--"])
        .arg(path)
        .stdin(Stdio::inherit())
        .output()?;
    if matches!(stage, "thir" | "typed")
        && !output.status.success()
        && path != std::path::Path::new("-")
    {
        let early = thir::early_dump(stage, path)?;
        if early.status.success() {
            return Ok(early);
        }
        eprint!("{}", String::from_utf8_lossy(&early.stderr));
    }
    Ok(output)
}

fn main() -> io::Result<ExitCode> {
    let mut args = env::args_os().skip(1);
    if args.len() == 0 || env::args_os().nth(1).as_deref() == Some("--explore".as_ref()) {
        args.next();
        let input = args.next();
        if args.next().is_some() {
            eprintln!("{HELP}");
            return Ok(ExitCode::from(2));
        }
        return explorer::run(input).map(|_| ExitCode::SUCCESS);
    }
    let mut stage = "ast";
    let mut format = "text";
    let mut path = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--version" | "-V") => {
                println!("nirvana {}", env!("CARGO_PKG_VERSION"));
                return Ok(ExitCode::SUCCESS);
            }
            Some("--help" | "-h") => {
                println!("{HELP}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--stage") => {
                stage = match args.next().as_deref().and_then(|s| s.to_str()) {
                    Some("ast") => "ast",
                    Some("expanded") => "expanded",
                    Some("hir") => "hir",
                    Some("thir") => "thir",
                    Some("mir") => "mir",
                    Some("regions") => "regions",
                    _ => {
                        eprintln!("Expected --stage ast, expanded, hir, thir, mir or regions");
                        return Ok(ExitCode::from(2));
                    }
                }
            }
            Some("--html") if format == "text" => format = "html",
            Some("--svg") if format == "text" => format = "svg",
            Some("--dot") if format == "text" => format = "dot",
            _ if path.is_none() && !arg.to_string_lossy().starts_with("--") => path = Some(arg),
            _ => {
                eprintln!("{HELP}");
                return Ok(ExitCode::from(2));
            }
        }
    }
    let Some(path) = path else {
        eprintln!("{HELP}");
        return Ok(ExitCode::from(2));
    };
    if stage == "regions" && (format == "text" || format == "html") && path != "-" {
        return regions::run(path.as_ref(), format == "html");
    }
    if stage == "regions" || format == "html" {
        eprintln!("Use --stage regions with a file and optional --html");
        return Ok(ExitCode::from(2));
    }
    if stage == "mir" {
        return mir::run(path.as_ref(), format);
    }
    let output = dump_stage(stage, path.as_ref())?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        return Ok(ExitCode::FAILURE);
    }

    let dump = String::from_utf8_lossy(&output.stdout);
    let tree = Node::parse(stage, &dump)?;
    let mut out = io::stdout().lock();
    let color = out.is_terminal()
        && env::var_os("NO_COLOR").is_none()
        && env::var("TERM").as_deref() != Ok("dumb");
    let result = if format == "svg" {
        tree.svg(&mut out)
    } else if format == "dot" {
        tree.graphviz(&mut out)
    } else {
        tree.draw(&mut out, "", color)
    };
    match result {
        Err(err) if err.kind() != io::ErrorKind::BrokenPipe => Err(err),
        _ => Ok(ExitCode::SUCCESS),
    }
}

struct Node {
    // Byte offset of the original struct header in this stage's dump.
    // Keep one shared dump, even for deeply nested expression trees.
    offset: usize,
    label: String,
    owner: String,
    children: Vec<Node>,
}

// The parser only passes lines borrowed directly from dump.lines().
fn offset(dump: &str, line: &str) -> usize {
    line.as_ptr() as usize - dump.as_ptr() as usize
}

impl Node {
    fn parse(stage: &str, dump: &str) -> io::Result<Self> {
        let mut tree = Self::parse_compiler_tree(stage, dump)?;
        tree.expand_labels();
        Ok(tree)
    }

    fn parse_compiler_tree(stage: &str, dump: &str) -> io::Result<Self> {
        if stage == "thir" {
            return thir::parse(dump);
        }
        let mut lines = dump.lines().peekable();
        let tree = if stage == "hir" {
            Node::hir(dump, &mut lines)?
        } else {
            if lines.next() != Some("Crate {") {
                return Err(io::Error::other("unexpected AST format from nightly rustc"));
            }
            let root = if stage == "expanded" {
                "Crate (expanded AST)"
            } else {
                "Crate"
            };
            Node::read(dump, root, 0, 0, &mut lines)
        };
        Ok(tree)
    }

    // HIR is dumped one definition at a time. Its signature and numbered
    // bodies are siblings, so keep both under the definition's full path.
    fn hir(dump: &str, lines: &mut Peekable<Lines<'_>>) -> io::Result<Self> {
        let mut root = Self {
            offset: 0,
            label: "Crate (HIR)".into(),
            owner: String::new(),
            children: Vec::new(),
        };
        while let Some(header) = lines.next() {
            if header.is_empty() {
                continue;
            }
            let path = header
                .strip_suffix(") => OwnerNodes {")
                .and_then(|id| id.split_once(']'))
                .ok_or_else(|| io::Error::other("unexpected HIR format from nightly rustc"))?
                .1;
            let node = Self::read(
                dump,
                path.trim_start_matches("::"),
                0,
                offset(dump, header),
                lines,
            );
            // The crate owner lists IDs of the definitions printed below it.
            if !path.is_empty() {
                root.children.push(node);
            }
            if lines.next() != Some("}") {
                return Err(io::Error::other("incomplete HIR owner"));
            }
        }
        Ok(root)
    }

    // Indentation defines the subtree boundary. Check it even on hidden lines,
    // so a closing brace ends a branch before the next sibling's fields.
    fn read(
        dump: &str,
        label: &str,
        depth: usize,
        start: usize,
        lines: &mut Peekable<Lines<'_>>,
    ) -> Self {
        let mut children = Vec::new();
        // The same kind (e.g. Path) can belong to Expr, Ty or Pat.
        // Track enclosing structs even when we hide them in the viewer.
        let mut structs = vec![(depth, label, start)];
        while let Some(&line) = lines.peek() {
            let content = line.trim_start();
            let indent = line.len() - content.len();
            if indent <= depth {
                break;
            }
            lines.next();
            while structs.last().is_some_and(|&(level, _, _)| level >= indent) {
                structs.pop();
            }
            // FnDeclFlags contains quoted compiler flags, not string literals.
            if content.starts_with("fn_decl_kind: FnDeclFlags(") {
                while lines
                    .next_if(|line| line.len() - line.trim_start().len() > indent)
                    .is_some()
                {}
                continue;
            }
            if let Some(name) = syntax_label(content, label) {
                let mut child = Self::read(dump, name, indent, offset(dump, line), lines);
                if content.starts_with("kind: ") {
                    let (_, owner, parent) = structs.last().unwrap();
                    child.offset = *parent;
                    child.owner = format!(" [{owner}]");
                }
                children.push(child);
            } else if let Some(header) = content.strip_suffix(" {") {
                // A named field such as "receiver: Expr {" also opens a struct.
                if let Some(owner) = header.split_whitespace().last() {
                    structs.push((indent, owner, offset(dump, line)));
                }
            }
        }
        Self::compact(label, start, children)
    }

    fn compact(label: &str, offset: usize, mut children: Vec<Self>) -> Self {
        // Keep a name, operator or literal on the same row as its kind.
        let mut title = label.to_owned();
        let count = match label {
            "Int" | "Bool" | "Str" | "Path" | "Lit" | "Literal"
                if children.iter().all(|c| c.children.is_empty()) =>
            {
                children.len()
            }
            "Binding" | "Fn" | "Ident" | "Binary" | "MethodCall" | "GenericParam" | "Struct"
            | "Enum" | "Variant" | "FieldDef" | "MacCall"
                if children
                    .first()
                    .is_some_and(|c| c.children.is_empty() && c.owner.is_empty()) =>
            {
                1
            }
            _ => 0,
        };
        for (i, child) in children.drain(..count).enumerate() {
            title.push_str(if label == "Path" && i > 0 { "::" } else { " " });
            // A type-relative HIR path starts with another Path node.
            if label == "Path" && child.owner == " [Ty]" {
                title.push_str(child.label.strip_prefix("Path ").unwrap_or(&child.label));
            } else {
                title.push_str(&child.label);
            }
        }
        Self {
            offset,
            label: title,
            owner: String::new(),
            children,
        }
    }

    fn svg(&self, out: &mut impl Write) -> io::Result<()> {
        // Keep source text in XML text nodes, separate from the viewer script.
        let (header, footer) = include_str!("viewer.svg")
            .split_once("<!-- tree -->")
            .unwrap();
        out.write_all(header.as_bytes())?;
        self.svg_node(out)?;
        out.write_all(footer.as_bytes())
    }

    fn svg_node(&self, out: &mut impl Write) -> io::Result<()> {
        let escape = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        if let Some(ty) = self.owner.strip_prefix(" : ") {
            writeln!(
                out,
                r#"<g><path/><g><rect y="-24" height="48" rx="10"/><text y="-3">{}</text><text class="type" y="14">{}</text></g><g>"#,
                escape(&self.label),
                escape(ty)
            )?;
        } else {
            writeln!(
                out,
                r#"<g><path/><g><rect y="-17" height="34" rx="10"/><text y="5">{}{}</text></g><g>"#,
                escape(&self.label),
                escape(&self.owner)
            )?;
        }
        for child in &self.children {
            child.svg_node(out)?;
        }
        writeln!(out, "</g></g>")
    }

    fn graphviz(&self, out: &mut impl Write) -> io::Result<()> {
        writeln!(
            out,
            r##"digraph syntax {{
  graph [rankdir=TB, ordering=out, nodesep=0.16, ranksep=0.35, pad=0.2]
  node [shape=box, style="rounded,filled", fontname="monospace", fontsize=11, color="#aec9dd", fontcolor="#163550"]
  edge [color="#7795aa", arrowsize=0.55]"##
        )?;
        self.dot_node(out, &mut 0)?;
        writeln!(out, "}}")
    }

    // Unique IDs keep repeated names in different branches separate.
    fn dot_node(&self, out: &mut impl Write, next: &mut usize) -> io::Result<()> {
        let id = *next;
        *next += 1;
        let fill = if self.children.is_empty() {
            "#fff3db"
        } else {
            "#e6f3ff"
        };
        let text = format!("{}{}", self.label, self.owner)
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        writeln!(out, r#"  n{id} [label="{text}", fillcolor="{fill}"]"#)?;
        for child in &self.children {
            writeln!(out, "  n{id} -> n{next}")?;
            child.dot_node(out, next)?;
        }
        Ok(())
    }

    fn draw(&self, out: &mut impl Write, prefix: &str, color: bool) -> io::Result<()> {
        let (start, end) = if color && !self.children.is_empty() {
            ("\x1b[1;36m", "\x1b[0m")
        } else {
            ("", "")
        };
        writeln!(out, "{start}{}{end}{}", self.label, self.owner)?;
        let children = &self.children;
        for (i, child) in children.iter().enumerate() {
            let last = i + 1 == children.len();
            let (branch, continuation) = if last {
                ("└── ", "    ")
            } else {
                ("├── ", "│   ")
            };
            write!(out, "{prefix}{branch}")?;
            child.draw(out, &format!("{prefix}{continuation}"), color)?;
        }
        Ok(())
    }
}

// Keep syntax and names, skipping spans, node IDs and other compiler metadata.
fn syntax_label<'a>(line: &'a str, parent: &str) -> Option<&'a str> {
    let line = line.trim_end_matches(',');
    match line {
        "kind: Inherited"
        | "kind: Block("
        | "node: ParentedNode {"
        | "node: Item("
        | "node: Crate("
        | "node: TraitItem("
        | "node: ImplItem(" => None,
        _ if line.ends_with(": Body {") => Some("Body"),
        _ if matches!(parent, "Int" | "ByteStr" | "Byte") && line.parse::<u128>().is_ok() => {
            Some(line)
        }
        "true" | "false" if parent == "Bool" => Some(line),
        "Crate {" | "Block {" | "Param {" | "GenericParam {" | "Arm {" | "Variant {"
        | "FieldDef {" | "ExprField {" => line.strip_suffix(" {"),
        _ if line.starts_with('"') => Some(line),
        _ if line.starts_with("lifetime(") => line.split_once(": ")?.1.strip_suffix(')'),
        _ => line
            .strip_prefix("kind: ")
            .or_else(|| line.strip_prefix("node: "))
            .or_else(|| line.strip_prefix("symbol: "))
            .or_else(|| {
                // Expanded identifiers carry nonzero syntax contexts.
                let (name, context) = line.rsplit_once('#')?;
                context.parse::<u32>().ok()?;
                Some(name)
            })
            .map(|name| {
                name.trim_start_matches("ident: ")
                    .trim_end_matches(['(', '{', ' '])
            }),
    }
}
