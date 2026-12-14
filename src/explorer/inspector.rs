//! Inspect a single occurrence in rustc's original debug output. Offsets
//! distinguish repeated identifiers and sibling expressions with the same kind.
use super::App;
use crossterm::event::KeyCode::{self, *};

pub struct Field {
    pub text: String,
    pub depth: usize,
    pub open: bool,
    pub parent: bool,
}

#[derive(Default)]
pub struct Inspector {
    pub title: String,
    pub fields: Vec<Field>,
    pub visible: Vec<usize>,
    pub cursor: usize,
    pub pan: usize,
}

fn indent(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

impl Inspector {
    pub fn open(a: &App) -> Option<Self> {
        let row = a.rows.get(a.cursor)?;
        let mut out = Self {
            title: row.text.clone(),
            ..Self::default()
        };
        if let Some(offset) = row.offset {
            let text = a.data.as_ref()?.dumps.get(a.stage)?.get(offset..)?;
            let header = text.lines().next()?;
            let base = indent(header);
            let whole = a.cursor == 0;
            for (i, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                if !whole
                    && i != 0
                    && indent(line) <= base
                    && !(a.stage == 3
                        && header.starts_with("DefId(")
                        && !line.starts_with("DefId("))
                {
                    break;
                }
                let field = line.trim();
                if matches!(field.trim_end_matches(','), "}" | ")" | "]") {
                    continue;
                }
                let depth = indent(line).saturating_sub(base);
                out.push(depth, field.to_owned());
            }
        } else if a.stage == 5 {
            let body = a.current()?;
            let block = body.blocks.get(a.cursor)?;
            out.title = format!("{}  /  Basic block {}", body.name, block.id);
            for p in body.points[block.first..]
                .iter()
                .take_while(|p| p.block == a.cursor)
            {
                out.push(0, format!("{}   {}", p.id, p.op));
            }
        } else if matches!(a.stage, 4 | 6) && !a.raw {
            let body = a.current()?;
            let p = body.points.get(a.cursor)?;
            out.title = format!("{}  /  {}", body.name, p.id);
            out.push(0, p.op.clone());
            if let Some(n) = p.line {
                out.push(0, format!("Source line {n}"))
            }
            for line in body.raw.lines() {
                let s = line.trim_start();
                if (s.starts_with("let ") || s.starts_with("debug "))
                    && s.split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|id| {
                            id.starts_with('_')
                                && p.op
                                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                                    .any(|v| v == id)
                        })
                {
                    out.push(0, s.into());
                }
            }
            for r in &body.regions {
                if r.contains(p) {
                    out.push(0, format!("Region {}   {}", r.id, r.ranges))
                }
            }
        } else {
            out.push(0, row.text.clone())
        }
        out.refresh();
        Some(out)
    }
    fn push(&mut self, depth: usize, text: String) {
        if let Some(prev) = self.fields.last_mut()
            && depth > prev.depth
        {
            prev.parent = true
        }
        self.fields.push(Field {
            text,
            depth,
            open: depth == 0,
            parent: false,
        })
    }
    fn refresh(&mut self) {
        self.visible.clear();
        let mut hidden = None;
        for (i, f) in self.fields.iter().enumerate() {
            if hidden.is_some_and(|depth| f.depth > depth) {
                continue;
            }
            hidden = if f.parent && !f.open {
                Some(f.depth)
            } else {
                None
            };
            self.visible.push(i);
        }
        self.cursor = self.cursor.min(self.visible.len().saturating_sub(1));
    }
    pub fn key(&mut self, key: KeyCode) {
        let Some(&index) = self.visible.get(self.cursor) else {
            return;
        };
        match key {
            Up | Char('k') => self.cursor = self.cursor.saturating_sub(1),
            Down | Char('j') => self.cursor += 1,
            Home => self.cursor = 0,
            End => self.cursor = self.visible.len(),
            PageUp => self.cursor = self.cursor.saturating_sub(10),
            PageDown => self.cursor += 10,
            Left => {
                self.pan = self.pan.saturating_sub(12);
                return;
            }
            Right => {
                self.pan = (self.pan + 12).min(65535);
                return;
            }
            Enter => {
                self.fields[index].open = !self.fields[index].open;
                self.refresh();
            }
            Char('a') => {
                let expand = self.fields.iter().any(|f| f.parent && !f.open);
                for f in &mut self.fields {
                    f.open = expand || f.depth == 0
                }
                self.refresh();
                self.cursor = self
                    .visible
                    .partition_point(|&n| n <= index)
                    .saturating_sub(1);
            }
            Backspace => {
                let depth = self.fields[index].depth;
                self.cursor = self.visible[..self.cursor]
                    .iter()
                    .rposition(|&n| self.fields[n].depth < depth)
                    .unwrap_or(0);
            }
            _ => return,
        }
        self.pan = 0;
        self.cursor = self.cursor.min(self.visible.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::{analysis, view};

    #[test]
    #[ignore = "requires nightly rustc"]
    fn repeated_bindings_have_independent_fields() {
        let source = "fn main() {\n    let value = 1;\n    let value = value + 1;\n}";
        let mut a = App {
            data: Some(analysis::analyze(source).unwrap()),
            ..App::default()
        };
        a.rows = view::rows(&a);
        let positions: Vec<_> = a
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.text.contains("Identifier value [Pattern]"))
            .map(|(n, _)| n)
            .collect();
        assert_eq!(positions.len(), 2);
        for (i, pos) in positions.iter().enumerate() {
            a.cursor = *pos;
            let mut details = Inspector::open(&a).unwrap();
            let expected = format!("main.rs:{}:", i + 2);
            assert!(details.fields.iter().any(|f| f.text.contains(&expected)));
            assert_eq!(
                details
                    .fields
                    .iter()
                    .filter(|f| f.text.contains("value#"))
                    .count(),
                1
            );
            let before = details.visible.len();
            details.key(Char('a'));
            assert!(details.visible.len() > before);
            details.key(Char('a'));
            assert_eq!(details.visible.len(), before);
        }
    }
}
