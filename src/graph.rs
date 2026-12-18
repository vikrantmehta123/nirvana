//! Vertical block ordering preserves MIR indices. Each edge owns two ports.
//! Interval coloring reuses outer lanes only for disjoint vertical runs.
use super::ui::{BLUE, DIM, FG, GREEN, PINK, SEL};
use crate::model::Graph;
use ratatui::{prelude::*, widgets::Paragraph};
use unicode_width::UnicodeWidthStr;
#[derive(Default)]
pub struct Diagram {
    pub function: usize,
    pub block: usize,
    pub x: usize,
    pub y: usize,
    pub history: Vec<usize>,
    pub edge: usize,
    pub tops: Vec<usize>,
    lines: Vec<Vec<String>>,
    width: usize,
    routes: Vec<Route>,
    heights: Vec<usize>,
}
struct Route {
    from: usize,
    to: usize,
    start: usize,
    end: usize,
    lane: usize,
    label: String,
}
impl Diagram {
    pub fn layout(&mut self, g: &Graph) {
        self.routes.clear();
        self.tops.clear();
        self.heights.clear();
        let mut incoming = vec![0; g.blocks.len()];
        self.width = 28;
        self.lines.clear();
        for b in &g.blocks {
            for (j, _) in &b.edges {
                incoming[*j] += 1
            }
            let mut rows = vec![];
            for s in &b.lines {
                let mut row = String::new();
                for ch in s.chars() {
                    if row.width() + unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) > 54 {
                        rows.push(row);
                        row = "  ".to_string()
                    }
                    row.push(ch)
                }
                rows.push(row)
            }
            for row in &rows {
                self.width = self.width.max(row.width() + 4)
            }
            self.lines.push(rows);
        }
        let mut y = 0;
        for (i, b) in g.blocks.iter().enumerate() {
            self.tops.push(y);
            let h = (self.lines[i].len() + 2).max(incoming[i] + b.edges.len() + 2);
            self.heights.push(h);
            y += h + 1;
        }
        let mut ports = vec![0; g.blocks.len()];
        for (i, b) in g.blocks.iter().enumerate() {
            for (n, (j, label)) in b.edges.iter().enumerate() {
                let start = self.tops[i] + 1 + incoming[i] + n;
                let end = self.tops[*j] + 1 + ports[*j];
                ports[*j] += 1;
                self.routes.push(Route {
                    from: i,
                    to: *j,
                    start,
                    end,
                    lane: 0,
                    label: label.clone(),
                });
            }
        }
        self.routes.sort_by_key(|e| e.start.min(e.end));
        let mut ends = Vec::new();
        for r in &mut self.routes {
            let lane = ends
                .iter()
                .position(|&y| y < r.start.min(r.end))
                .unwrap_or(ends.len());
            if lane == ends.len() {
                ends.push(0)
            }
            ends[lane] = r.start.max(r.end);
            r.lane = lane
        }
        self.center()
    }
    pub fn center(&mut self) {
        self.y = self
            .tops
            .get(self.block)
            .copied()
            .unwrap_or(0)
            .saturating_sub(2);
        self.x = 0;
        self.edge = 0
    }
    pub fn go(&mut self, i: usize) {
        self.history.push(self.block);
        self.block = i;
        self.center()
    }
    pub fn adjacent(&self, g: &Graph, forward: bool) -> Vec<usize> {
        if forward {
            g.blocks[self.block].edges.iter().map(|e| e.0).collect()
        } else {
            g.blocks
                .iter()
                .enumerate()
                .filter(|(_, b)| b.edges.iter().any(|e| e.0 == self.block))
                .map(|(i, _)| i)
                .collect()
        }
    }
    pub fn draw(&self, f: &mut Frame, area: Rect, g: &Graph) {
        let mut paint = |x: usize, y: usize, s: &str, col: Color, bg: Color| {
            if y < self.y || y - self.y >= area.height as usize || x >= self.x + area.width as usize
            {
                return;
            }
            let dx = x.saturating_sub(self.x) as u16;
            let rect = Rect::new(
                area.x + dx,
                area.y + (y - self.y) as u16,
                (area.width - dx).min(
                    s.width()
                        .saturating_sub(self.x.saturating_sub(x))
                        .min(65535) as u16,
                ),
                1,
            );
            f.render_widget(
                Paragraph::new(s)
                    .fg(col)
                    .bg(bg)
                    .scroll((0, self.x.saturating_sub(x).min(65535) as u16)),
                rect,
            )
        };
        let w = self.width;
        for (i, b) in g.blocks.iter().enumerate() {
            let y = self.tops[i];
            let h = self.heights[i];
            if y + h <= self.y || y >= self.y + area.height as usize {
                continue;
            }
            let color = if i == self.block {
                BLUE
            } else if b.lines[0].contains("cleanup") {
                PINK
            } else {
                DIM
            };
            let bg = if i == self.block { SEL } else { super::ui::BG };
            paint(0, y, &format!("╭{}╮", "─".repeat(w - 2)), color, bg);
            for row in 0..h - 2 {
                let s = self.lines[i].get(row).map_or("", String::as_str);
                paint(
                    0,
                    y + 1 + row,
                    &format!("│ {s}{}│", " ".repeat(w - 3 - s.width())),
                    if row == 0 { GREEN } else { FG },
                    bg,
                );
            }
            paint(0, y + h - 1, &format!("╰{}╯", "─".repeat(w - 2)), color, bg);
        }
        let bg = super::ui::BG;
        let offset = self
            .routes
            .iter()
            .map(|e| e.label.width())
            .max()
            .unwrap_or(0)
            + 4;
        for r in &self.routes {
            let x = w + offset + 2 * r.lane;
            let col = if r.from == self.block {
                BLUE
            } else if r.to == self.block {
                GREEN
            } else {
                DIM
            };
            for y in (r.start.min(r.end) + 1).max(self.y)
                ..r.start.max(r.end).min(self.y + area.height as usize)
            {
                paint(x, y, "│", col, bg)
            }
        }
        for r in &self.routes {
            let col = if r.from == self.block {
                BLUE
            } else if r.to == self.block {
                GREEN
            } else {
                DIM
            };
            let down = r.start < r.end;
            let n = offset + 2 * r.lane;
            paint(
                w,
                r.start,
                &format!(
                    "─{}{}{}",
                    r.label,
                    "─".repeat(n - 1 - r.label.width()),
                    if down { "╮" } else { "╯" }
                ),
                col,
                bg,
            );
            paint(
                w,
                r.end,
                &format!("◀{}{}", "─".repeat(n - 1), if down { "╯" } else { "╮" }),
                col,
                bg,
            );
        }
    }
}
