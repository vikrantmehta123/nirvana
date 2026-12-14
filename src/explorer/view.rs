use super::{App, STAGES, TOUR, analysis::Body};
use crate::Node;
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Paragraph, Wrap},
};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
use unicode_width::UnicodeWidthStr;

const BG: Color = Color::Rgb(15, 18, 27);
const PANEL: Color = Color::Rgb(22, 27, 40);
const LINE: Color = Color::Rgb(52, 65, 86);
const ACTIVE: Color = Color::Rgb(43, 54, 76);
const WHITE: Color = Color::Rgb(230, 236, 248);
const DIM: Color = Color::Rgb(147, 162, 189);
const RUST: Color = Color::Rgb(255, 152, 103);
const MINT: Color = Color::Rgb(102, 224, 188);
const BLUE: Color = Color::Rgb(126, 191, 255);
const LILAC: Color = Color::Rgb(193, 166, 255);
const RED: Color = Color::Rgb(255, 121, 137);

pub(super) struct Row {
    pub text: String,
    pub line: Option<usize>,
    pub offset: Option<usize>,
    pub tree_id: Option<usize>,
    pub target: Option<usize>,
    color: Color,
}
impl Row {
    fn new(text: impl Into<String>, color: Color) -> Self {
        Self {
            text: text.into(),
            line: None,
            offset: None,
            tree_id: None,
            target: None,
            color,
        }
    }
}
fn tree(node: &Node, rows: &mut Vec<Row>, folded: &HashSet<usize>, prefix: String, branch: &str) {
    // Nodes stay in place until the next analysis, when folds are reset.
    let id = std::ptr::from_ref(node) as usize;
    let leaf = node.children.is_empty();
    let closed = folded.contains(&id);
    let marker = if leaf {
        "·"
    } else if closed {
        "▸"
    } else {
        "▾"
    };
    let color = if node.label.contains("Borrow")
        || node.label.contains("Lifetime")
        || node.label.starts_with('\'')
    {
        RUST
    } else if leaf {
        DIM
    } else if node.label.starts_with("Function") || branch.is_empty() {
        MINT
    } else {
        BLUE
    };
    let mut row = Row::new(
        format!("{prefix}{branch}{marker} {}{}", node.label, node.owner),
        color,
    );
    row.offset = Some(node.offset);
    if !leaf {
        row.tree_id = Some(id)
    }
    rows.push(row);
    if closed {
        return;
    }
    let indent = match branch {
        "├─" => "│ ",
        "└─" => "  ",
        _ => "",
    };
    for (i, c) in node.children.iter().enumerate() {
        tree(
            c,
            rows,
            folded,
            format!("{prefix}{indent}"),
            if i + 1 == node.children.len() {
                "└─"
            } else {
                "├─"
            },
        );
    }
}
pub(super) fn rows(app: &App) -> Vec<Row> {
    let Some(data) = &app.data else { return vec![] };
    let mut rows = vec![];
    if app.stage < 4 {
        match &data.trees[app.stage] {
            Ok(root) => tree(root, &mut rows, &app.folded, String::new(), ""),
            Err(e) => rows.extend(e.lines().map(|s| Row::new(s, RED))),
        }
    } else if app.stage == 8 {
        rows.extend(
            data.diagnostics
                .lines()
                .map(|s| Row::new(s, if s.starts_with("error") { RED } else { WHITE })),
        );
        if rows.is_empty() {
            rows.push(Row::new("✓ rustc completed without diagnostics.", MINT))
        }
    } else if let Some(body) = app.current() {
        let region = body.regions.get(app.region);
        match app.stage {
            4 if app.raw => rows.extend(body.raw.lines().map(|s| Row::new(s, WHITE))),
            5 => {
                for b in &body.blocks {
                    let mut row = Row::new(&b.id, MINT);
                    row.line = body.points[b.first].line;
                    rows.push(row);
                }
            }
            7 => {
                if let Some(r) = region {
                    for c in &r.constraints {
                        let mut parts = c.split_whitespace();
                        let a = parts.next().unwrap_or_default().trim_end_matches(':');
                        let b = parts.next().unwrap_or_default();
                        let other = if a == r.id { b } else { a };
                        let reason = c.split_once("due to ").map_or("", |(_, s)| s);
                        let mut row = Row::new(
                            format!("{a}  ⊇  {b}   {reason}"),
                            if a == r.id { MINT } else { LILAC },
                        );
                        row.target = body.regions.iter().position(|r| r.id == other);
                        row.line = c
                            .split_once("main.rs:")
                            .and_then(|(_, s)| s.split(':').next()?.parse().ok());
                        rows.push(row);
                    }
                    rows.push(Row::new(format!("Contains  {}", r.ranges), BLUE));
                }
            }
            _ => {
                for p in &body.points {
                    let (symbol, color) = if app.stage == 6
                        && let Some(r) = region
                    {
                        if r.loan.as_ref().is_some_and(|(_, pt)| pt == &p.id) {
                            ("◆", RUST)
                        } else if r.contains(p) && r.invalid.contains(&p.id) {
                            ("!", RED)
                        } else if r.contains(p) {
                            ("●", MINT)
                        } else {
                            ("·", DIM)
                        }
                    } else if p.op.contains(" -> ") {
                        ("↳", LILAC)
                    } else if p.op.contains(" = &") {
                        ("◆", RUST)
                    } else if p.op.starts_with("Storage") {
                        (" ", DIM)
                    } else {
                        (" ", WHITE)
                    };
                    let mut row = Row::new(format!("{symbol} {:9} {}", p.id, p.op.as_str()), color);
                    row.line = p.line;
                    rows.push(row);
                }
            }
        }
    } else {
        rows.push(Row::new(
            "No MIR body available. Press 9 for diagnostics.",
            RUST,
        ));
    }
    rows
}

fn panel(title: String, color: Color) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(LINE)
        .bg(PANEL)
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(color).bold(),
        ))
}
static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(//.*|"(?:\\.|[^"\\])*"|'\w+'?|\b(?:fn|mut|let|if|else|pub|return|for|in|while|struct|impl|use|enum|match|move|async|await|trait|where|const|mod|ref|loop|break|type)\b|\b(?:str|bool|usize|i32|u32|true|false|[A-Z]\w*)\b|\w+!|&)"#).unwrap()
});
fn highlight(text: &str) -> Line<'static> {
    let mut spans = vec![];
    let mut end = 0;
    for m in TOKENS.find_iter(text) {
        spans.push(text[end..m.start()].to_owned().fg(WHITE));
        let s = m.as_str();
        let color = match s.chars().next() {
            Some('/') => DIM,
            Some('"') => MINT,
            Some('\'' | '&') => RUST,
            _ if s.ends_with('!') => BLUE,
            Some(c)
                if c.is_uppercase()
                    || matches!(
                        s,
                        "str" | "bool" | "usize" | "i32" | "u32" | "true" | "false"
                    ) =>
            {
                BLUE
            }
            _ => LILAC,
        };
        spans.push(s.to_string().fg(color));
        end = m.end();
    }
    spans.push(text[end..].to_owned().fg(WHITE));
    Line::from(spans)
}
fn source(f: &mut Frame, area: Rect, a: &App) {
    let editing = a.editor.as_ref();
    let name = if editing.is_some() {
        "EDIT  /  scratch.rs"
    } else if a.source == super::LAST {
        "last_use.rs"
    } else if a.source == a.original {
        &a.filename
    } else if a.source == super::CHOOSE {
        "choose.rs"
    } else {
        "scratch.rs"
    };
    let block = panel(
        format!("◈  {name}"),
        if editing.is_some() { RUST } else { WHITE },
    );
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.width < 8 || inner.height == 0 {
        return;
    }
    let text = editing.map_or(&a.source, |e| &e.text);
    let (line, col) = if let Some(e) = editing {
        let (y, x) = e.position();
        (y + 1, x)
    } else {
        let row = a.rows.get(a.cursor).and_then(|r| r.line);
        let lesson = a.lesson.and_then(|i| TOUR[i].line(&a.source));
        let diagnostic = a
            .data
            .as_ref()
            .filter(|_| a.stage == 8)
            .and_then(|d| d.error_line);
        (row.or(diagnostic).or(lesson).unwrap_or(0), 0)
    };
    let h = inner.height as usize;
    let top = a
        .source_top
        .filter(|_| editing.is_none())
        .unwrap_or_else(|| {
            line.saturating_sub(h / 2 + 1)
                .min((text.matches('\n').count() + 1).saturating_sub(h))
        });
    let scroll = col.saturating_sub(inner.width as usize - 8);
    for (y, s) in text.split('\n').skip(top).take(h).enumerate() {
        let n = top + y + 1;
        let r = Rect::new(inner.x, inner.y + y as u16, inner.width, 1);
        let active = n == line;
        let bg = if active { ACTIVE } else { PANEL };
        f.render_widget(
            Paragraph::new(format!("{n:>4} {}", if active { "▎" } else { " " }))
                .fg(if active { RUST } else { DIM })
                .bg(bg),
            r,
        );
        f.render_widget(
            Paragraph::new(highlight(&s.replace('\t', "    ")))
                .scroll((0, scroll.min(65535) as u16))
                .bg(bg),
            Rect::new(r.x + 6, r.y, r.width - 6, 1),
        );
        if active && editing.is_some() {
            f.set_cursor_position((r.x + 6 + (col - scroll) as u16, r.y))
        }
    }
}
mod graph;
/// One glyph per MIR point, grouped by block. Keep the selected point in
/// view even in large bodies, without implying that block order is a path.
fn region_strip(f: &mut Frame, area: Rect, a: &App, b: &Body) {
    let Some(r) = b.regions.get(a.region) else {
        return;
    };
    let half = area.width.saturating_sub(4) as usize / 4;
    let first = a.cursor.saturating_sub(half);
    let mut spans = vec!["  ".fg(DIM)];
    for (i, p) in b.points.iter().enumerate().skip(first).take(2 * half + 1) {
        if b.blocks[p.block].first == i {
            spans.push("│".fg(LINE))
        }
        let glyph = if r.loan.as_ref().is_some_and(|(_, id)| id == &p.id) {
            "◆".fg(RUST)
        } else if !r.contains(p) {
            "·".fg(DIM)
        } else if r.invalid.contains(&p.id) {
            "!".fg(RED)
        } else {
            "━".fg(MINT)
        };
        spans.push(if i == a.cursor {
            glyph.reversed().bold()
        } else {
            glyph
        });
    }
    f.render_widget(Line::from(spans), area);
}
fn inspect(f: &mut Frame, area: Rect, a: &App) {
    let body = a.current().filter(|_| (4..8).contains(&a.stage));
    let title = match body {
        Some(b) => format!(
            "{}  /  {}    {}/{}",
            STAGES[a.stage],
            b.name,
            a.cursor + 1,
            a.rows.len()
        ),
        None => format!("{}    {} rows", STAGES[a.stage], a.rows.len()),
    };
    let block = panel(title, MINT);
    let mut inner = block.inner(area);
    f.render_widget(block, area);
    let status = if a.pending.is_some() {
        "  Building compiler views…"
    } else {
        &a.error
    };
    if !status.is_empty() {
        f.render_widget(
            Paragraph::new(status).fg(RUST).wrap(Wrap { trim: false }),
            inner,
        );
        return;
    }
    if let Some(b) = body {
        if a.stage == 5 {
            graph::draw(f, inner, b, a);
            return;
        }
        let header = if a.raw {
            " rustc  /  NLL snapshot".to_string()
        } else if matches!(a.stage, 6 | 7) {
            b.regions
                .get(a.region)
                .map(|r| {
                    let name = r
                        .loan
                        .as_ref()
                        .map_or("region".to_string(), |(loan, id)| format!("{loan} @ {id}"));
                    format!(
                        " {}   {}    {}",
                        r.id,
                        name,
                        if a.stage == 6 {
                            "◆ issue  ● inside  ! potential invalidation"
                        } else {
                            "A ⊇ B   A outlives B"
                        }
                    )
                })
                .unwrap_or_default()
        } else {
            format!(" _0=return  {}", b.locals)
        };
        f.render_widget(Paragraph::new(header).fg(BLUE), inner);
        inner.y += 1;
        inner.height = inner.height.saturating_sub(1);
        if a.stage == 6 && inner.height >= 7 {
            region_strip(f, inner, a, b);
            inner.y += 1;
            inner.height -= 1;
        }
    }
    // Unfold the selected value in place. Arrow keys still pan the exact
    // unwrapped line, and the inspector can use the full terminal width.
    let height = inner.height as usize;
    let extra = a
        .rows
        .get(a.cursor)
        .filter(|_| a.horizontal == 0)
        .map_or(0, |row| {
            row.text.width().saturating_sub(1) / inner.width.max(1) as usize
        })
        .min(height / 3);
    let h = height - extra;
    let top = a
        .cursor
        .saturating_sub(h / 2)
        .min(a.rows.len().saturating_sub(h));
    let mut y = inner.y;
    for (i, row) in a.rows.iter().enumerate().skip(top).take(h) {
        let active = i == a.cursor;
        let mut line = Paragraph::new(row.text.as_str())
            .fg(row.color)
            .scroll((0, a.horizontal as u16));
        let mut size = 1;
        if active {
            line = line.bg(ACTIVE).bold();
            if extra > 0 {
                line = line.wrap(Wrap { trim: false });
                size += extra as u16;
            }
        }
        f.render_widget(line, Rect::new(inner.x, y, inner.width, size));
        y += size;
    }
}
const HELP: &str = "  EXPLORER
  1–9 / Tab    Jump between compiler views
  i            Inspect node fields or MIR details
  ↑ ↓   j k    Move selection     ← →   Pan long lines
  PgUp PgDn    Move ten rows      Home End   First / last
  J K          Scroll source      f   Full-width view
  /            Search rows        .   Next match
  b B          Next / previous MIR body
  Enter        Fold tree, MIR → CFG, Loans → Regions
  CFG          ↑ ↓ choose edge, Enter follow, g block list
  [ ]          Cycle loans then other inferred regions
  Regions      Enter follows the other region in a constraint
  Backspace    Retrace CFG or region path

  WORKSPACE
  e            Edit a temporary copy or paste a file
  Ctrl+A       Clear draft        F5   Analyze draft
  0 / d        Original source / latest analyzed draft
  r            Toggle raw dump in MIR
  t            Start tour         n p   Next / previous step
  Esc          Cancel edit or leave tour
  q            Quit               Ctrl+C   Quit anywhere";

pub(super) fn draw(f: &mut Frame, a: &App) {
    let area = f.area();
    f.render_widget(Block::default().bg(BG).fg(WHITE), area);
    if area.width < 66 || area.height < 20 {
        f.render_widget(
            Paragraph::new("Nirvana needs at least 66 × 20 cells. Resize or press Ctrl+C to quit.")
                .fg(RUST)
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    let lesson = a.lesson.filter(|_| a.editor.is_none());
    let [header, tour_bar, tabs, main, keys, hints] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let (status, color) = if a.pending.is_some() {
        ("◌  Analyzing", BLUE)
    } else if !a.error.is_empty() || a.data.as_ref().is_some_and(|d| d.failed) {
        ("×  Check report", RED)
    } else {
        ("✓  Compiled", MINT)
    };
    f.render_widget(
        Line::from(vec![
            "  ◢ ".fg(RUST),
            "NIRVANA ".fg(WHITE).bold(),
            format!(
                " /  {}",
                [
                    "Abstract syntax tree",
                    "Expanded abstract syntax tree",
                    "High-level intermediate representation",
                    "Typed high-level intermediate representation",
                    "Mid-level intermediate representation",
                    "Control-flow graph",
                    "Loans",
                    "Regions",
                    "Compiler report"
                ][a.stage]
            )
            .fg(DIM),
        ]),
        header,
    );
    f.render_widget(
        Line::from(if area.width < 79 {
            "  ●  ".to_string()
        } else {
            format!("{status}  ")
        })
        .right_aligned()
        .fg(color),
        header,
    );
    let mut stages = vec![];
    for (i, name) in STAGES.iter().enumerate() {
        let title = if area.width >= 92 {
            format!(" {} {name} ", i + 1)
        } else {
            format!(" {name} ")
        };
        stages.push(if i == a.stage {
            title.bg(RUST).fg(BG).bold()
        } else {
            title.fg(DIM)
        });
    }
    f.render_widget(Line::from(stages), tabs);
    if a.full {
        inspect(f, main, a)
    } else if a.editor.is_some() {
        source(f, main, a)
    } else {
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
                .areas(main);
        source(f, left, a);
        inspect(f, right, a);
    }
    if let Some(i) = lesson {
        let nav = if area.width < 76 {
            "‹ p   n ›"
        } else if i + 1 == TOUR.len() {
            "‹ p Prev   n Finish"
        } else {
            "‹ p Prev   n Next ›"
        };
        f.render_widget(
            Line::from(format!(
                "  LIFETIMES  {:02}/{}  {}",
                i + 1,
                TOUR.len(),
                TOUR[i].title
            ))
            .fg(RUST)
            .bold(),
            tour_bar,
        );
        f.render_widget(
            Line::from(format!("{nav}  ")).right_aligned().fg(BLUE),
            tour_bar,
        );
    }
    let (actions, footer) = if a.editor.is_some() {
        (
            "  F5 Analyze   Esc Cancel   Ctrl+A Clear   Paste to insert",
            "  Temporary copy",
        )
    } else {
        let actions = match a.stage {
            0..=3 => "  ↑↓ Select   Enter Fold   / Search   . Next match   ←→ Pan",
            4 => "  ↑↓ Step   Enter Graph   r Raw   b Body   ←→ Pan   / Search",
            5 if a.map => "  ↑↓ Block   Enter Open   Backspace Back   / Find   g Graph",
            5 => "  ↑↓ Edge   Enter Follow   Backspace Back   ←→ Block   g List",
            6 => "  [ ] Region   ↑↓ Step   Enter Constraints   b Body   ←→ Pan",
            7 => "  [ ] Region   Enter Follow   Backspace Back   ↑↓ Rule   ←→ Pan",
            _ => "  ↑↓ Scroll   ←→ Pan   / Search   . Next match",
        };
        (
            actions,
            "  i Inspect  Tab Stage  e Edit  t Tour  f Focus  ? Help  q Quit",
        )
    };
    f.render_widget(Line::from(actions).fg(BLUE), keys);
    if let Some(query) = &a.search {
        f.render_widget(Line::from(format!("  / {query}▎")).fg(RUST), hints)
    } else {
        f.render_widget(Line::from(footer).fg(DIM), hints)
    }
    if let Some(inspector) = &a.inspector {
        fields(f, inspector);
    }
    if a.help {
        f.render_widget(ratatui::widgets::Clear, area);
        f.render_widget(
            Paragraph::new(HELP)
                .fg(WHITE)
                .block(panel("Nirvana   /   Press any key to return".into(), RUST)),
            area,
        );
    }
}

fn fields(f: &mut Frame, d: &super::inspector::Inspector) {
    let area = f.area();
    f.render_widget(ratatui::widgets::Clear, area);
    let block = panel(format!("Inspect  /  {}", d.title), RUST);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [list, detail, keys] = Layout::vertical([
        Constraint::Min(4),
        Constraint::Length(7),
        Constraint::Length(1),
    ])
    .areas(inner);
    let height = list.height as usize;
    let top = d
        .cursor
        .saturating_sub(height / 2)
        .min(d.visible.len().saturating_sub(height));
    for (pos, &index) in d.visible.iter().enumerate().skip(top).take(height) {
        let row = &d.fields[index];
        let arrow = if !row.parent {
            "·"
        } else if row.open {
            "▾"
        } else {
            "▸"
        };
        let prefix = " ".repeat(row.depth / 2);
        let line = Line::from(vec![
            format!(" {prefix}{arrow} ").fg(MINT),
            row.text.as_str().fg(if row.parent { BLUE } else { WHITE }),
        ]);
        let widget = Paragraph::new(line).scroll((0, d.pan as u16));
        f.render_widget(
            if pos == d.cursor {
                widget.bg(ACTIVE).bold()
            } else {
                widget
            },
            Rect::new(list.x, list.y + (pos - top) as u16, list.width, 1),
        );
    }
    if let Some(&index) = d.visible.get(d.cursor) {
        let text = &d.fields[index].text;
        let name = text.split([':', ' ', '(', '{']).next().unwrap_or_default();
        let label = match name {
            "ty" if text.contains("FnDef(") => {
                "Type · FnDef = function definition · DefId = definition identifier"
            }
            "ty" => "Type",
            "ty_span" => "Type span",
            "pat_kind" => "Pattern kind",
            "FnDef" => "Function definition",
            "fn_decl_kind" => "Function declaration kind",
            "var" => "Variable",
            "lit" => "Literal",
            "mutbl" => "Mutability",
            "pat" => "Pattern",
            "attrs" => "Attributes",
            "vis" => "Visibility",
            "sig" => "Signature",
            "decl" => "Declaration",
            "ident" => "Identifier",
            "args" => "Arguments",
            "params" => "Parameters",
            "id" => "Identifier",
            "hir_id" => "High-level intermediate representation identifier",
            "span" => "Source span",
            "def_id" | "DefId" => "Definition identifier",
            "expr" => "Expression",
            "stmts" => "Statements",
            "kind" => {
                let variant = text
                    .trim_start_matches("kind: ")
                    .split(['(', ' ', '{', ','])
                    .next()
                    .unwrap_or_default();
                if variant.is_empty() {
                    "Variant"
                } else {
                    crate::labels::kind(variant)
                }
            }
            "op" => "Operator",
            _ => crate::labels::kind(name),
        };
        let title = if label != name {
            label
        } else {
            "Selected value"
        };
        f.render_widget(
            Paragraph::new(text.as_str())
                .wrap(Wrap { trim: false })
                .fg(WHITE)
                .block(panel(title.into(), MINT)),
            detail,
        );
    }
    f.render_widget(
        Line::from(" ↑↓ Select  Enter Fold  a All  ←→ Pan  Backspace Parent  i Close").fg(BLUE),
        keys,
    );
}
