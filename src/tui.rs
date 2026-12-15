use std::io;

use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, List, ListItem, ListState, Paragraph};
use ratatui::{DefaultTerminal, Frame};

use crate::ast_visitor::{Ast, Field, NodeKind};

const BACKGROUND: Color = Color::Rgb(17, 24, 35);
const FOREGROUND: Color = Color::Rgb(226, 235, 245);
const MUTED: Color = Color::Rgb(148, 166, 187);
const ACCENT: Color = Color::Rgb(100, 222, 193);
const BORDER: Color = Color::Rgb(68, 88, 110);
const SELECTED: Color = Color::Rgb(36, 65, 78);
const TYPE_NAME: Color = Color::Rgb(136, 194, 255);
const LITERAL: Color = Color::Rgb(255, 196, 114);
const FIELD_NAME: Color = Color::Rgb(209, 166, 255);
const FIELD_VALUE: Color = Color::Rgb(135, 226, 178);

pub fn run(ast: &Ast<'_>) -> io::Result<()> {
    ratatui::run(|terminal| {
        execute!(io::stdout(), EnableMouseCapture)?;
        let _mouse = MouseCapture;
        Explorer::new(ast).run(terminal)
    })
}

struct MouseCapture;

impl Drop for MouseCapture {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture);
    }
}

struct Explorer<'a> {
    ast: &'a Ast<'a>,
    expanded: Vec<bool>,
    tree: ListState,
    inspector: Option<Inspector>,
}

struct Inspector {
    content: Inspection,
    selection: ListState,
}

enum Inspection {
    Fields(Vec<ListItem<'static>>),
    Debug {
        lines: Vec<String>,
        column: usize,
        last_column: usize,
    },
}

impl Inspection {
    fn len(&self) -> usize {
        match self {
            Self::Fields(entries) => entries.len(),
            Self::Debug { lines, .. } => lines.len(),
        }
    }

    fn rows(&self) -> Vec<ListItem<'static>> {
        match self {
            Self::Fields(entries) => entries.clone(),
            Self::Debug { lines, column, .. } => lines
                .iter()
                .map(|line| ListItem::new(line.chars().skip(*column).collect::<String>()))
                .collect(),
        }
    }
}

struct TreeRow {
    id: usize,
    guide: String,
}

impl<'a> Explorer<'a> {
    fn new(ast: &'a Ast<'a>) -> Self {
        Self {
            ast,
            expanded: vec![true; ast.nodes.len()],
            tree: ListState::default().with_selected(Some(0)),
            inspector: None,
        }
    }

    fn run(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        loop {
            let mut rows = Vec::new();
            self.visible_rows(0, &mut String::new(), None, &mut rows);

            let mut list_area = Rect::default();
            terminal.draw(|frame| list_area = self.render(frame, &rows))?;

            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    if self.key(key, &rows) {
                        return Ok(());
                    }
                }
                Event::Mouse(mouse) => self.mouse(mouse, list_area, &rows),
                _ => {}
            }
        }
    }

    fn visible_rows(
        &self,
        id: usize,
        prefix: &mut String,
        last_sibling: Option<bool>,
        rows: &mut Vec<TreeRow>,
    ) {
        let (joint, continuation) = match last_sibling {
            None => ("", ""),
            Some(false) => ("├─ ", "│  "),
            Some(true) => ("└─ ", "   "),
        };
        rows.push(TreeRow {
            id,
            guide: format!("{prefix}{joint}"),
        });
        if self.expanded[id] {
            let original_length = prefix.len();
            prefix.push_str(continuation);
            let children = &self.ast.nodes[id].children;
            for (index, &child) in children.iter().enumerate() {
                self.visible_rows(child, prefix, Some(index + 1 == children.len()), rows);
            }
            prefix.truncate(original_length);
        }
    }

    fn render(&mut self, frame: &mut Frame<'_>, rows: &[TreeRow]) -> Rect {
        let area = frame.area();
        frame.render_widget(Block::new().style(Style::new().bg(BACKGROUND)), area);
        let [header, pane, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .areas(area);
        let heading = Line::from(vec![
            Span::styled(
                " Nirvana ",
                Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" /  Rust AST", Style::new().fg(FOREGROUND)),
        ]);
        frame.render_widget(Paragraph::new(heading), header);

        let (title, items, state, help) = if let Some(inspector) = &mut self.inspector {
            let index = self.tree.selected().unwrap_or(0);
            let id = rows[index].id;
            let node = &self.ast.nodes[id];
            let label = format!("{} {}", node.kind.name(), display_text(&node.detail));
            let (view, help) = match inspector.content {
                Inspection::Fields(_) => {
                    ("Fields", " ↑↓ Move    d Rustc debug    Esc Back    q Quit")
                }
                Inspection::Debug { .. } => (
                    "Rustc debug",
                    " ↑↓ Move    ←→ Pan    i Fields    Esc Back    q Quit",
                ),
            };
            (
                format!(" {view} · {} ", label.trim_end()),
                inspector.content.rows(),
                &mut inspector.selection,
                help,
            )
        } else {
            let items = rows
                .iter()
                .map(|row| {
                    let node = &self.ast.nodes[row.id];
                    let marker = match (node.children.is_empty(), self.expanded[row.id]) {
                        (true, _) => "  ",
                        (false, true) => "▾ ",
                        (false, false) => "▸ ",
                    };
                    let (name_color, detail_color) = match node.kind {
                        NodeKind::Syntax(_) => (TYPE_NAME, FOREGROUND),
                        NodeKind::Literal => (LITERAL, LITERAL),
                    };
                    ListItem::new(Line::from(vec![
                        Span::styled(row.guide.as_str(), Style::new().fg(BORDER)),
                        Span::styled(marker, Style::new().fg(ACCENT)),
                        Span::styled(node.kind.name(), Style::new().fg(name_color)),
                        Span::styled(
                            format!(" {}", display_text(&node.detail)),
                            Style::new().fg(detail_color),
                        ),
                    ]))
                })
                .collect();
            (
                format!(" Syntax tree · {} nodes ", self.ast.nodes.len()),
                items,
                &mut self.tree,
                " ↑↓ Move    Enter Toggle    ←→ Navigate    i Fields    d Debug    q Quit",
            )
        };

        let border = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(BORDER))
            .title(Span::styled(title, Style::new().fg(ACCENT)));
        let list_area = border.inner(pane);
        let list = List::new(items)
            .block(border)
            .style(Style::new().fg(FOREGROUND))
            .highlight_symbol(" › ")
            .highlight_style(Style::new().bg(SELECTED).add_modifier(Modifier::BOLD));
        frame.render_stateful_widget(list, pane, state);
        frame.render_widget(Paragraph::new(help).style(Style::new().fg(MUTED)), footer);
        list_area
    }

    fn key(&mut self, key: KeyEvent, rows: &[TreeRow]) -> bool {
        if key.code == KeyCode::Char('q') {
            return true;
        }

        let selected = self.tree.selected().unwrap_or(0);
        let id = rows[selected].id;
        let node = &self.ast.nodes[id];

        if key.kind == KeyEventKind::Press && matches!(key.code, KeyCode::Char('i' | 'd')) {
            let debug = key.code == KeyCode::Char('d');
            if self.inspector.as_ref().is_some_and(|inspector| {
                debug == matches!(inspector.content, Inspection::Debug { .. })
            }) {
                self.inspector = None;
            } else {
                let content = if debug {
                    let lines: Vec<_> = node.debug_dump().lines().map(display_text).collect();
                    let last_column = lines
                        .iter()
                        .map(|line| line.chars().count())
                        .max()
                        .unwrap_or(0)
                        .saturating_sub(1);
                    Inspection::Debug {
                        lines,
                        column: 0,
                        last_column,
                    }
                } else {
                    let mut entries = Vec::new();
                    field_rows(&node.fields, 0, &mut entries);
                    if entries.is_empty() {
                        entries.push(ListItem::new("No fields").style(Style::new().fg(MUTED)));
                    }
                    Inspection::Fields(entries)
                };
                self.inspector = Some(Inspector {
                    content,
                    selection: ListState::default().with_selected(Some(0)),
                });
            }
            return false;
        }

        if let Some(inspector) = &mut self.inspector {
            match (&mut inspector.content, key.code) {
                (_, KeyCode::Esc) if key.kind == KeyEventKind::Press => self.inspector = None,
                (Inspection::Debug { column, .. }, KeyCode::Left) => {
                    *column = column.saturating_sub(8);
                }
                (
                    Inspection::Debug {
                        column,
                        last_column,
                        ..
                    },
                    KeyCode::Right,
                ) => {
                    *column = (*column + 8).min(*last_column);
                }
                (content, other) => navigate(&mut inspector.selection, content.len(), other),
            }
            return false;
        }

        match key.code {
            KeyCode::Esc => return true,
            KeyCode::Enter if key.kind == KeyEventKind::Press && !node.children.is_empty() => {
                self.expanded[id] = !self.expanded[id];
            }
            KeyCode::Right | KeyCode::Char('l') if !node.children.is_empty() => {
                if self.expanded[id] {
                    self.tree.select(Some(selected + 1));
                } else {
                    self.expanded[id] = true;
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                if self.expanded[id] && !node.children.is_empty() {
                    self.expanded[id] = false;
                } else if let Some(parent) = node.parent {
                    self.tree
                        .select(rows.iter().position(|row| row.id == parent));
                }
            }
            other => navigate(&mut self.tree, rows.len(), other),
        }
        false
    }

    fn mouse(&mut self, event: MouseEvent, area: Rect, rows: &[TreeRow]) {
        if !area.contains(Position::new(event.column, event.row)) {
            return;
        }
        let (selection, count) = if let Some(inspector) = &mut self.inspector {
            (&mut inspector.selection, inspector.content.len())
        } else {
            (&mut self.tree, rows.len())
        };
        match event.kind {
            MouseEventKind::ScrollUp => navigate(selection, count, KeyCode::Up),
            MouseEventKind::ScrollDown => navigate(selection, count, KeyCode::Down),
            MouseEventKind::Down(MouseButton::Left) => {
                let index = selection.offset() + usize::from(event.row - area.y);
                if index < count {
                    selection.select(Some(index));
                    if self.inspector.is_none() {
                        let id = rows[index].id;
                        if !self.ast.nodes[id].children.is_empty() {
                            self.expanded[id] = !self.expanded[id];
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn navigate(selection: &mut ListState, count: usize, key: KeyCode) {
    let current = selection.selected().unwrap_or(0);
    let last = count.saturating_sub(1);
    let index = match key {
        KeyCode::Up | KeyCode::Char('k') => current.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => (current + 1).min(last),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => return,
    };
    selection.select((count > 0).then_some(index));
}

fn field_rows(fields: &[Field], depth: usize, rows: &mut Vec<ListItem<'static>>) {
    for field in fields {
        rows.push(ListItem::new(Line::from(vec![
            Span::styled(
                format!("{}{}  ", "  ".repeat(depth), field.name),
                Style::new().fg(FIELD_NAME),
            ),
            Span::styled(display_text(&field.value), Style::new().fg(FIELD_VALUE)),
        ])));
        field_rows(&field.children, depth + 1, rows);
    }
}

fn display_text(value: &str) -> String {
    value.replace('\n', "\\n").replace(char::is_control, "�")
}
