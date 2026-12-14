//! A bounded neighborhood keeps loops and very large matches navigable.
//! Render the same fork and join when stepping through a simple diamond.
use super::{ACTIVE, App, BLUE, Body, DIM, MINT, PANEL, RUST, WHITE};
use crate::explorer::analysis::Block as BasicBlock;
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Paragraph},
};

fn edge_name<'a>(block: &BasicBlock, label: &'a str) -> &'a str {
    match label {
        "0" if block.boolean => "false",
        "otherwise" if block.boolean => "true",
        "return" => "success",
        "goto" => "next",
        other => other,
    }
}

fn preview(b: &Body, i: usize, source: &[&str]) -> String {
    let block = &b.blocks[i];
    let end = b.blocks.get(i + 1).map_or(b.points.len(), |n| n.first);
    let term = &b.points[end - 1].op;
    if term == "return;" {
        return "return".into();
    }
    if term == "resume;" {
        return "resume unwind".into();
    }
    let p = b.points[block.first..end]
        .iter()
        .find(|p| !p.op.starts_with("Storage") && !p.op.starts_with("FakeRead"))
        .unwrap_or(&b.points[end - 1]);
    if let Some(line) = p.line
        && let Some(code) = source.get(line.saturating_sub(1))
    {
        let code = code.trim().trim_end_matches('{').trim();
        if !matches!(code, "" | "}" | "};") {
            return format!("L{line}  {code}");
        }
    }
    term.rsplit_once(" -> ")
        .map_or(term.as_str(), |(s, _)| s)
        .into()
}

fn card(f: &mut Frame, rect: Rect, id: &str, summary: String, current: bool, next: bool) {
    let (marker, color) = if current {
        ("● ", RUST)
    } else if next {
        ("▶ ", MINT)
    } else {
        ("", DIM)
    };
    let border = Block::bordered()
        .border_type(if current {
            BorderType::Thick
        } else {
            BorderType::Rounded
        })
        .border_style(color)
        .title(format!(" {marker}{id} ").fg(color).bold())
        .bg(if current { ACTIVE } else { PANEL });
    f.render_widget(
        Paragraph::new(summary).centered().fg(WHITE).block(border),
        rect,
    );
}

fn diamond(b: &Body) -> Option<usize> {
    if b.blocks.len() != 4 || b.blocks[0].edges.len() != 2 {
        return None;
    }
    let mut joins = b.blocks[0].edges.iter().map(|(_, id)| {
        let branch = b.blocks.iter().find(|n| n.id == *id)?;
        if branch.edges.len() != 1 {
            return None;
        }
        b.blocks
            .iter()
            .position(|n| n.id == branch.edges[0].1 && n.edges.is_empty())
    });
    let left = joins.next()??;
    (joins.next()?? == left).then_some(left)
}

fn row(f: &mut Frame, area: Rect, y: u16, text: String, color: Color) {
    if y < area.height {
        f.render_widget(
            Line::from(text).centered().fg(color),
            Rect::new(area.x, area.y + y, area.width, 1),
        )
    }
}

pub(super) fn draw(f: &mut Frame, area: Rect, b: &Body, a: &App) {
    let Some(active) = b.blocks.get(a.cursor) else {
        return;
    };
    let source = a.source.lines().collect::<Vec<_>>();
    if a.map {
        let h = area.height as usize;
        let top = a
            .cursor
            .saturating_sub(h / 2)
            .min(b.blocks.len().saturating_sub(h));
        for (i, block) in b.blocks.iter().enumerate().skip(top).take(h) {
            let dest = block
                .edges
                .iter()
                .map(|(_, id)| id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let line = Line::from(vec![
                format!("  {:6}", block.id).fg(RUST),
                format!(
                    "{:16}",
                    if dest.is_empty() {
                        "exit".into()
                    } else {
                        format!("→ {dest}")
                    }
                )
                .fg(BLUE),
                preview(b, i, &source).fg(WHITE),
            ]);
            f.render_widget(
                if i == a.cursor {
                    line.bg(ACTIVE).bold()
                } else {
                    line
                },
                Rect::new(area.x, area.y + (i - top) as u16, area.width, 1),
            );
        }
        return;
    }
    let next = active.edges.get(a.horizontal).map(|(_, id)| id.as_str());
    let path = a
        .route
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(|(i, _)| b.blocks[*i].id.as_str())
        .chain([active.id.as_str()])
        .collect::<Vec<_>>()
        .join(" › ");
    row(f, area, 0, format!("History   {path}"), DIM);
    let join = diamond(b);
    let root = if join.is_some() { 0 } else { a.cursor };
    let head = &b.blocks[root];
    let width = area.width;
    let mid = width / 2;
    let half = mid - 2;
    let center_width = (width - 4).min(42);
    let center = |y| Rect::new(area.x + mid - center_width / 2, area.y + y, center_width, 3);
    let show = |f: &mut Frame, rect: Rect, i: usize| {
        let id = &b.blocks[i].id;
        card(
            f,
            rect,
            id,
            preview(b, i, &source),
            a.cursor == i,
            next == Some(id.as_str()),
        );
    };
    show(f, center(1), root);
    let n = head.edges.len();
    let selected = if root == a.cursor { a.horizontal } else { 0 };
    if n == 0 {
        row(f, area, 5, "End of path".into(), MINT);
    } else if n == 1 {
        let (label, id) = &head.edges[0];
        row(f, area, 4, format!("│  {}", edge_name(head, label)), MINT);
        row(f, area, 5, "▼".into(), MINT);
        if let Some(i) = b.blocks.iter().position(|bl| bl.id == *id) {
            show(f, center(6), i)
        }
    } else {
        let first = selected.min(n - 2);
        let arm = mid / 2;
        let bar = "─".repeat(arm.saturating_sub(1) as usize);
        row(f, area, 4, format!("╭{bar}┴{bar}╮"), BLUE);
        for side in 0..2 {
            let (label, id) = &head.edges[first + side];
            let x = area.x + 1 + side as u16 * mid;
            let chosen = next == Some(id.as_str()) && root == a.cursor && side + first == selected;
            let caption = format!("▼ {}", edge_name(head, label));
            f.render_widget(
                Line::from(caption)
                    .centered()
                    .fg(if chosen { MINT } else { DIM })
                    .bold(),
                Rect::new(x, area.y + 5, half, 1),
            );
            if let Some(i) = b.blocks.iter().position(|bl| bl.id == *id) {
                show(f, Rect::new(x, area.y + 6, half, 3), i)
            }
        }
        if let Some(i) = join {
            row(f, area, 9, format!("╰{bar}┬{bar}╯"), BLUE);
            row(f, area, 10, "▼".into(), BLUE);
            if area.height >= 14 {
                show(f, center(11), i)
            } else {
                row(f, area, 11, format!("{}  return", b.blocks[i].id), MINT)
            }
        }
    }
    let bottom = if join.is_some() { 14 } else { 10 };
    if area.height > bottom {
        let label = if let Some((label, dest)) = active.edges.get(a.horizontal) {
            format!(
                "Enter  →  {dest}   ·   {}   {}/{}",
                edge_name(active, label),
                a.horizontal + 1,
                active.edges.len()
            )
        } else {
            "Backspace  ·  Retrace".into()
        };
        row(f, area, bottom, label, MINT);
    }
    // A scrollable edge list gives every match arm and cleanup path a name.
    let available = area.height.saturating_sub(bottom + 2) as usize;
    if available > 0 && join.is_none() {
        let start = a.horizontal.saturating_sub(available - 1);
        for (i, (label, id)) in active.edges.iter().enumerate().skip(start).take(available) {
            let chosen = i == a.horizontal;
            let dest = b
                .blocks
                .iter()
                .position(|n| n.id == *id)
                .map(|j| preview(b, j, &source))
                .unwrap_or_default();
            let line = Line::from(vec![
                format!(
                    " {} {:12} → {id}   ",
                    if chosen { "▶" } else { " " },
                    edge_name(active, label)
                )
                .fg(if chosen { MINT } else { BLUE }),
                dest.fg(WHITE),
            ]);
            f.render_widget(
                if chosen { line.bg(ACTIVE) } else { line },
                Rect::new(area.x, area.y + bottom + 2 + (i - start) as u16, width, 1),
            );
        }
    }
}
