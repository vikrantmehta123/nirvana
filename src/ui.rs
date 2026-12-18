use crate::{
    cargo::Cli,
    graph::Diagram,
    model::*,
    nav::Nav,
    session::{self, Event as Update, TABS},
};
use crossterm::event::{self, KeyCode as K, KeyEvent, KeyEventKind, KeyModifiers as M};
use ratatui::{
    prelude::*,
    widgets::{Block as Panel, Paragraph},
};
use std::{collections::HashMap, io, sync::mpsc, time::Duration};

pub const BG: Color = Color::Rgb(30, 30, 46);
pub const FG: Color = Color::Rgb(205, 214, 244);
pub const BLUE: Color = Color::Rgb(137, 180, 250);
pub const GREEN: Color = Color::Rgb(166, 227, 161);
pub const PINK: Color = Color::Rgb(243, 139, 168);
pub const DIM: Color = Color::Rgb(147, 153, 178);
pub const SEL: Color = Color::Rgb(69, 71, 90);
const PURPLE: Color = Color::Rgb(203, 166, 247);
const GOLD: Color = Color::Rgb(249, 226, 175);
const CYAN: Color = Color::Rgb(137, 220, 235);
const ORANGE: Color = Color::Rgb(250, 179, 135);
const AST: usize = 2;
const HIR: usize = 3;
const THIR: usize = 5;
const MIR: usize = 6;
const CFG: usize = 7;

fn structure(i: usize, phase: usize) -> &'static str {
    match i {
        HIR => "hir-tree",
        THIR => "thir-flat",
        MIR | CFG => PHASES[phase],
        _ => TABS[i].1,
    }
}

const PHASES: [&str; 3] = ["mir", "built", "analysis"];
const HELP: &str = "rustviz    ·    Esc to return
Tab / Shift+Tab   Next / previous representation
j k  ↓ ↑           Move one row
h l  ← →           Parent / child or fold / open
Enter             Follow link, toggle, or focus inspector field
Space             Toggle expansion
e c / E C         Expand or collapse subtree / whole tree
[ ]               Previous / next sibling
i / Esc           Inspector / up one level
Backspace         Return from a jump
v                 Native rustc text / structure
p                 MIR phase (optimized, built, analysis)
s                 Source range or macro call site
m                 Map current span to next structure
/  n N            Search, next / previous match
g G  Ctrl+d/u     First / last, half pages
H L               Scroll horizontally
!                 Diagnostics
r  ?  q           Reload, help, quit

Control flow
[ ]               Previous / next body
j k               Next / previous block
← → ↑ ↓           Pan
a d               Select edge index
l h               Follow successor / predecessor
Enter             Jump between CFG and MIR block
i                 Inspect block
Backspace         Return to previous block";
#[derive(Default)]
struct Tab {
    nav: Nav,
    text: bool,
    lines: Vec<String>,
    row: usize,
    scroll: usize,
}
struct Overlay {
    title: String,
    lines: Vec<String>,
    row: usize,
    loc: Option<Location>,
}
struct App {
    cli: Cli,
    rx: mpsc::Receiver<Update>,
    arenas: HashMap<&'static str, Arena>,
    tabs: [Tab; TABS.len()],
    tab: usize,
    phase: usize,
    progress: String,
    diag: String,
    edit: Option<String>,
    overlay: Option<Overlay>,
    graph: Diagram,
    height: usize,
    notice: String,
}
impl App {
    fn new(cli: Cli) -> Self {
        let rx = session::start(cli.clone());
        Self {
            cli,
            rx,
            arenas: HashMap::new(),
            tabs: std::array::from_fn(|i| Tab {
                text: i == HIR,
                ..Default::default()
            }),
            tab: AST,
            phase: 0,
            progress: "Starting".into(),
            diag: String::new(),
            edit: None,
            overlay: None,
            graph: Diagram::default(),
            height: 20,
            notice: String::new(),
        }
    }
    fn mode(&self) -> &'static str {
        structure(self.tab, self.phase)
    }
    fn update(&mut self, u: Update) {
        match u {
            Update::Progress(s) => self.progress = s,
            Update::Done => self.progress.clear(),
            Update::Diagnostic(s) => {
                self.diag.push_str(&s);
                self.diag.push('\n');
            }
            Update::Text(i, l) => self.tabs[i].lines = l,
            Update::Data(name, a) => {
                for (i, tab) in self.tabs.iter_mut().enumerate().skip(AST) {
                    if structure(i, 0) == name {
                        let n = &mut tab.nav;
                        if i == THIR {
                            n.hierarchy(&a)
                        }
                        n.open.insert(0);
                        n.rebuild(&a);
                    }
                }
                if name == "mir"
                    && let Some(g) = a.graphs.first()
                {
                    self.graph.layout(g)
                }
                self.arenas.insert(name, a);
            }
        }
    }
    fn source(&mut self, l: Location) {
        let path = self.cli.path.join(&l.file);
        match std::fs::read_to_string(path) {
            Ok(s) => {
                self.overlay = Some(Overlay {
                    title: format!(
                        "{}:{}:{} {}",
                        l.file,
                        l.line,
                        l.col + 1,
                        if l.generated {
                            "≈ macro call site"
                        } else {
                            ""
                        }
                    ),
                    lines: s.lines().map(str::to_owned).collect(),
                    row: l.line.saturating_sub(5),
                    loc: Some(l),
                })
            }
            Err(e) => self.notice = format!("{} • {e}", l.file),
        }
    }
    fn mapped(&mut self) {
        if !self.structured() || self.tabs[self.tab].text {
            self.notice = "Select a structural node to map its span".into();
            return;
        }
        let Some(loc) = self.arenas.get(self.mode()).and_then(|a| {
            let nav = &self.tabs[self.tab].nav;
            if self.tab == CFG && nav.focus.is_empty() {
                let block = a
                    .graphs
                    .get(self.graph.function)?
                    .blocks
                    .get(self.graph.block)?;
                a.location(a.child(block.id, "terminator")?)
            } else {
                a.location(nav.selected)
            }
        }) else {
            self.notice = "No source span".into();
            return;
        };
        for offset in 1..TABS.len() {
            let i = (self.tab + offset) % TABS.len();
            if !(AST..CFG).contains(&i) {
                continue;
            }
            let mode = structure(i, self.phase);
            let Some(a) = self.arenas.get(mode) else {
                continue;
            };
            if let Some((id, _)) = a
                .nodes
                .iter()
                .enumerate()
                .filter_map(|(id, n)| {
                    n.loc.as_ref().filter(|l| l.file == loc.file).map(|l| {
                        (
                            id,
                            (
                                l.line.abs_diff(loc.line),
                                l.col.abs_diff(loc.col),
                                l.end.abs_diff(loc.end),
                                l.last.abs_diff(loc.last),
                            ),
                        )
                    })
                })
                .min_by_key(|x| x.1)
            {
                self.tab = i;
                self.tabs[i].text = false;
                self.tabs[i].nav.jump(a, a.nodes[id].parent.unwrap_or(id));
                self.notice = "≈ nearest source span • multiple matches possible".into();
                return;
            }
        }
        self.notice = "No corresponding source file".into()
    }
    fn key(&mut self, key: KeyEvent) -> bool {
        let k = match (key.code, key.modifiers.contains(M::CONTROL)) {
            (K::Char('d'), true) => K::PageDown,
            (K::Char('u'), true) => K::PageUp,
            (K::Char('c'), true) => return false,
            (code, _) => code,
        };
        self.notice.clear();
        let half = (self.height / 2).max(1) as isize;
        if let Some(q) = &mut self.edit {
            match k {
                K::Esc => self.edit = None,
                K::Enter => {
                    self.tabs[self.tab].nav.query = self.edit.take().unwrap();
                    self.search(true)
                }
                K::Char(c) => q.push(c),
                K::Backspace => {
                    q.pop();
                }
                _ => {}
            }
            return true;
        }
        if k == K::Char('q') {
            return false;
        }
        if let Some(o) = &mut self.overlay {
            if matches!(k, K::Esc | K::Char('?' | '!' | 's')) {
                self.overlay = None
            } else {
                o.row = moved(o.row, k, half, o.lines.len())
            }
            return true;
        }
        match k {
            K::Tab => self.tab = (self.tab + 1) % TABS.len(),
            K::BackTab => self.tab = (self.tab + TABS.len() - 1) % TABS.len(),
            K::Char('r') => {
                if self.progress.is_empty() {
                    *self = Self::new(self.cli.clone())
                } else {
                    self.notice = "Compilation in progress".into()
                }
            }
            K::Char('?' | '!') => {
                let help = k == K::Char('?');
                self.overlay = Some(Overlay {
                    title: if help { "Keys" } else { "Diagnostics" }.into(),
                    lines: if help { HELP } else { &self.diag }
                        .lines()
                        .map(str::to_owned)
                        .collect(),
                    row: 0,
                    loc: None,
                })
            }
            K::Char('/') => self.edit = Some(String::new()),
            K::Char('n' | 'N') => self.search(k == K::Char('n')),
            K::Char('m') => self.mapped(),
            K::Char('p') if matches!(self.tab, MIR | CFG) => {
                for delta in 1..=3 {
                    let phase = (self.phase + delta) % 3;
                    if let Some(a) = self.arenas.get(PHASES[phase]) {
                        self.phase = phase;
                        for i in [MIR, CFG] {
                            let n = &mut self.tabs[i].nav;
                            *n = Nav::default();
                            n.open.insert(0);
                            n.rebuild(a)
                        }
                        self.graph = Diagram::default();
                        if let Some(g) = a.graphs.first() {
                            self.graph.layout(g)
                        }
                        break;
                    }
                }
            }
            K::Char('v') if self.structured() => {
                self.tabs[self.tab].text = !self.tabs[self.tab].text
            }
            _ => self.local(k, half),
        }
        true
    }
    fn structured(&self) -> bool {
        self.tab >= AST
    }
    fn search(&mut self, forward: bool) {
        let text = !self.structured() || self.tabs[self.tab].text;
        let mode = self.mode();
        let t = &mut self.tabs[self.tab];
        if text {
            let len = t.lines.len();
            let q = t.nav.query.to_lowercase();
            for n in 1..=len {
                let i = (t.row + if forward { n } else { len - n }) % len;
                if t.lines[i].to_lowercase().contains(&q) {
                    t.row = i;
                    break;
                }
            }
        } else if let Some(a) = self.arenas.get(mode) {
            if self.tab == CFG && t.nav.focus.is_empty() {
                let q = t.nav.query.to_lowercase();
                let len = a.graphs.len();
                for n in 1..=len {
                    let i = (self.graph.function + if forward { n } else { len - n }) % len;
                    if a.graphs[i].name.to_lowercase().contains(&q) {
                        self.graph = Diagram::default();
                        self.graph.function = i;
                        self.graph.layout(&a.graphs[i]);
                        break;
                    }
                }
            } else {
                t.nav.search(a, forward)
            }
        }
    }
    fn local(&mut self, k: K, half: isize) {
        let mode = self.mode();
        let text = !self.structured() || self.tabs[self.tab].text;
        let t = &mut self.tabs[self.tab];
        let n = &mut t.nav;
        if k == K::Char('H') {
            n.x = n.x.saturating_sub(8)
        }
        if k == K::Char('L') {
            n.x += 8
        }
        if text {
            t.row = moved(t.row, k, half, t.lines.len());
            return;
        }
        let Some(a) = self.arenas.get(mode) else {
            return;
        };
        let id = n.selected;
        if self.tab == CFG && n.focus.is_empty() {
            let d = &mut self.graph;
            let Some(g) = a.graphs.get(d.function) else {
                return;
            };
            let b = &g.blocks[d.block];
            match k {
                K::Char('s') => {
                    if let Some(l) = a.child(b.id, "terminator").and_then(|i| a.location(i)) {
                        self.source(l.clone())
                    }
                }
                K::Char('i') => {
                    n.jump(a, b.id);
                    n.inspect(a)
                }
                K::Enter => {
                    self.tab = MIR;
                    self.tabs[MIR].text = false;
                    self.tabs[MIR].nav.jump(a, b.id)
                }
                K::Char('[' | ']') => {
                    let len = a.graphs.len();
                    let i = (d.function + if k == K::Char(']') { 1 } else { len - 1 }) % len;
                    *d = Diagram::default();
                    d.function = i;
                    d.layout(&a.graphs[i])
                }
                K::Char('d') => d.edge += 1,
                K::Char('a') => d.edge = d.edge.saturating_sub(1),
                K::Char('l' | 'h') => {
                    let v = d.adjacent(g, k == K::Char('l'));
                    if !v.is_empty() {
                        d.go(v[d.edge % v.len()])
                    }
                }
                K::Backspace => {
                    if let Some(i) = d.history.pop() {
                        d.block = i;
                        d.center()
                    }
                }
                K::Left | K::Char('H') => d.x = d.x.saturating_sub(6),
                K::Right | K::Char('L') => d.x += 6,
                K::Up => d.y = d.y.saturating_sub(2),
                K::Down => d.y += 2,
                _ => {
                    let j = moved(d.block, k, half, g.blocks.len());
                    if j != d.block {
                        d.go(j)
                    }
                }
            }
            return;
        }
        match k {
            K::Char('s') => {
                if let Some(l) = a.location(id) {
                    self.source(l.clone())
                } else {
                    self.notice = "No source span".into()
                }
            }
            K::Char('i') => n.inspect(a),
            K::Esc => n.escape(a),
            K::Enter
                if self.tab == MIR && n.focus.is_empty() && a.nodes[id].ty == "BasicBlockData" =>
            {
                for (i, g) in a.graphs.iter().enumerate() {
                    if let Some(j) = g.blocks.iter().position(|b| b.id == id) {
                        self.tab = CFG;
                        self.tabs[CFG].text = false;
                        self.tabs[CFG].nav.focus.clear();
                        self.graph = Diagram::default();
                        self.graph.function = i;
                        self.graph.block = j;
                        self.graph.layout(g);
                        break;
                    }
                }
            }
            K::Enter if self.tab == CFG && a.nodes[id].link.is_some() => {
                n.enter(a);
                n.inspect(a)
            }
            K::Enter => n.enter(a),
            K::Char(' ') => n.toggle(a),
            K::Backspace => n.undo(a),
            K::Left | K::Char('h') => {
                if n.open.contains(&id) {
                    n.toggle(a)
                } else if n.focus.last() != Some(&id)
                    && let Some(p) = n.parent(a, id)
                {
                    n.selected = p
                }
            }
            K::Right | K::Char('l') => {
                if let Some(&j) = n.children(a, id).first() {
                    if n.open.contains(&id) {
                        n.selected = j
                    } else {
                        n.toggle(a)
                    }
                }
            }
            K::Char('e' | 'c' | 'E' | 'C') => n.subtree(
                a,
                matches!(k, K::Char('E' | 'C')),
                matches!(k, K::Char('e' | 'E')),
            ),
            K::Char('[' | ']') => n.sibling(a, if k == K::Char(']') { 1 } else { -1 }),
            _ => {
                let at = n.at();
                n.step(moved(at, k, half, n.rows.len()) as isize - at as isize)
            }
        }
    }
}
fn moved(i: usize, k: K, half: isize, len: usize) -> usize {
    let delta = match k {
        K::Char('g') => return 0,
        K::Char('G') => return len.saturating_sub(1),
        K::Char('j') | K::Down => 1,
        K::Char('k') | K::Up => -1,
        K::PageDown => half,
        K::PageUp => -half,
        _ => 0,
    };
    i.saturating_add_signed(delta).min(len.saturating_sub(1))
}
fn highlight(s: &str, range: Option<(usize, usize)>) -> Line<'static> {
    use rustc_lexer::{FrontmatterAllowed, TokenKind as T, tokenize};
    let mut line = Line::default();
    let mut byte = 0;
    let mut pos = 0;
    for token in tokenize(s, FrontmatterAllowed::No) {
        let end = byte + token.len as usize;
        let word = &s[byte..end];
        byte = end;
        let col=match token.kind{
 T::LineComment{..}|T::BlockComment{..}=>DIM,
 T::Literal{..} if word.starts_with(['"','\''])=>GREEN,T::Literal{..}=>ORANGE,
 T::Ident if "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self static struct super trait type unsafe use where while yield".split_whitespace().any(|k|k==word)=>PURPLE,
 T::Ident if word.starts_with(char::is_uppercase)=>GOLD,T::Ident=>BLUE,_=>FG,
 };
        if let Some((lo, hi)) = range {
            for ch in word.chars() {
                let mut span = Span::styled(ch.to_string(), col);
                if (lo..hi).contains(&pos) {
                    span = span.bg(GOLD).fg(BG)
                }
                line.push_span(span);
                pos += 1;
            }
        } else {
            line.push_span(Span::styled(word.replace('\t', "    "), col));
        }
    }
    line
}
fn track(top: &mut usize, at: usize, h: usize) {
    *top = (*top).min(at).max((at + 1).saturating_sub(h))
}
fn tree(a: &Arena, n: &mut Nav, area: Rect, f: &mut Frame) {
    let h = area.height as usize;
    let at = n.at();
    track(&mut n.top, at, h);
    for (row, &(id, depth)) in n.rows.iter().skip(n.top).take(h).enumerate() {
        let node = &a.nodes[id];
        let branch = !n.children(a, id).is_empty();
        let icon = if !branch {
            "· "
        } else if n.open.contains(&id) {
            "▾ "
        } else {
            "▸ "
        };
        let mut prefix = String::new();
        let mut cur = id;
        for level in 0..depth {
            let Some(p) = n.parent(a, cur) else { break };
            let last = n.children(a, p).last() == Some(&cur);
            prefix.push_str(match (level == 0, last) {
                (true, true) => "─└",
                (true, false) => "─├",
                (false, true) => "  ",
                (false, false) => " │",
            });
            cur = p
        }
        let color = if branch { BLUE } else { GREEN };
        let value = a.summary(id);
        let ty = if n.focus.last() == Some(&id) {
            node.full.map_or(node.ty.as_str(), |j| a.types[j].as_str())
        } else {
            &node.ty
        };
        let shade = if node.value.starts_with("unsupported") {
            PINK
        } else if node.ty == "Symbol" {
            GOLD
        } else if node.ty == "Span" || node.ty.ends_with("Id") {
            DIM
        } else if branch {
            PURPLE
        } else {
            ORANGE
        };
        let mut line = Line::from(vec![
            prefix.chars().rev().collect::<String>().fg(DIM),
            icon.fg(color),
            format!("{} ", node.field).fg(CYAN),
            ty.fg(color),
            format!("  {value}").fg(shade),
        ]);
        if let Some(target) = node.link {
            line.push_span(format!("  ↗ #{}", target).fg(GOLD))
        }
        let bg = if n.selected == id { SEL } else { BG };
        f.render_widget(
            Paragraph::new(line)
                .bg(bg)
                .scroll((0, n.x.min(65535) as u16)),
            Rect::new(area.x, area.y + row as u16, area.width, 1),
        );
    }
}
impl App {
    fn draw(&mut self, f: &mut Frame) {
        let full = f.area();
        if full.width < 4 || full.height < 3 {
            return;
        }
        f.render_widget(Panel::default().bg(BG), full);
        let [bar, area, status] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(full);
        self.height = area.height as usize;
        let mut start = self.tab;
        let mut width = TABS[start].0.len() + 2;
        while start > 0 && width + TABS[start - 1].0.len() + 4 < bar.width as usize {
            start -= 1;
            width += TABS[start].0.len() + 2
        }
        let mut tabs = Line::default();
        if start > 0 {
            tabs.push_span("‹".fg(DIM))
        }
        for (i, (s, _)) in TABS.iter().enumerate().skip(start) {
            let span = format!(" {s} ");
            tabs.push_span(if self.tab == i {
                span.bg(BLUE).fg(BG).bold()
            } else {
                span.fg(DIM)
            });
        }
        f.render_widget(tabs, bar);
        let mode = self.mode();
        let mut hint = String::new();
        let text = !self.structured() || self.tabs[self.tab].text;
        let t = &mut self.tabs[self.tab];
        if let Some(o) = &self.overlay {
            hint = format!("{}  •  Esc return", o.title);
            for (j, s) in o.lines.iter().enumerate().skip(o.row).take(self.height) {
                let line = if let Some(l) = &o.loc {
                    let r = if (l.line..=l.end).contains(&(j + 1)) {
                        Some((
                            if j + 1 == l.line { l.col } else { 0 },
                            if j + 1 == l.end { l.last } else { usize::MAX },
                        ))
                    } else {
                        None
                    };
                    let mut line = highlight(s, r);
                    line.spans.insert(0, format!("{:>5}  ", j + 1).fg(DIM));
                    line
                } else {
                    Line::from(s.as_str()).fg(FG)
                };
                f.render_widget(
                    line,
                    Rect::new(area.x, area.y + (j - o.row) as u16, area.width, 1),
                );
            }
        } else if text && !t.lines.is_empty() {
            track(&mut t.scroll, t.row, self.height);
            for (j, s) in t.lines.iter().enumerate().skip(t.scroll).take(self.height) {
                let mut line = highlight(s, None);
                line.spans.insert(0, format!("{:>5}  ", j + 1).fg(DIM));
                f.render_widget(
                    Paragraph::new(line)
                        .bg(if j == t.row { SEL } else { BG })
                        .scroll((0, t.nav.x.min(65535) as u16)),
                    Rect::new(area.x, area.y + (j - t.scroll) as u16, area.width, 1),
                );
            }
            hint = format!(
                "{}  {}/{}  v view",
                TABS[self.tab].0,
                t.row + 1,
                t.lines.len()
            )
        } else if !text && let Some(a) = self.arenas.get(mode) {
            if self.tab == CFG && t.nav.focus.is_empty() {
                let d = &self.graph;
                if let Some(g) = a.graphs.get(d.function) {
                    d.draw(f, area, g);
                    let target = |forward| {
                        let v = d.adjacent(g, forward);
                        if v.is_empty() {
                            "—".into()
                        } else {
                            format!("bb{}", v[d.edge % v.len()])
                        }
                    };
                    hint = format!(
                        "{mode}  bb{}  h ← {}  l → {}  [] body  {}",
                        d.block,
                        target(false),
                        target(true),
                        g.name
                    )
                } else {
                    hint = "No MIR bodies".into()
                }
            } else {
                tree(a, &mut t.nav, area, f);
                let n = &t.nav;
                let focus = if n.focus.is_empty() {
                    "i inspect".to_string()
                } else {
                    format!("Inspector #{} • Esc up", n.selected)
                };
                hint = format!(
                    "{}  {}  {}/{}  {}",
                    if self.tab == MIR {
                        mode
                    } else {
                        TABS[self.tab].0
                    },
                    focus,
                    n.at() + 1,
                    n.rows.len(),
                    a.location(n.selected).map_or(String::new(), |l| format!(
                        "{}{}:{}:{}",
                        if l.generated { "≈ " } else { "" },
                        l.file,
                        l.line,
                        l.col + 1
                    ))
                );
            }
        } else {
            let msg = if self.progress.is_empty() {
                if self.diag.is_empty() {
                    "No bodies available. Try v for native text."
                } else {
                    &self.diag
                }
            } else {
                &self.progress
            };
            f.render_widget(
                Paragraph::new(msg).fg(if self.progress.is_empty() { PINK } else { BLUE }),
                area,
            )
        }
        let mut foot = Line::default();
        if let Some(q) = &self.edit {
            foot.push_span(format!(" /{q}▏").fg(GOLD))
        } else {
            if !self.diag.is_empty() {
                foot.push_span(" ! diagnostics ".fg(PINK))
            }
            if !self.notice.is_empty() {
                foot.push_span(format!(" {} ", self.notice).fg(GOLD))
            }
            if !self.progress.is_empty() {
                foot.push_span(format!(" {} ", self.progress).fg(BLUE))
            }
            foot.push_span(format!(" {hint}  ").fg(FG));
            foot.push_span("Tab views   / find   ? help   q quit".fg(DIM))
        }
        f.render_widget(foot.bg(SEL), status)
    }
}
pub fn run(cli: Cli) -> io::Result<()> {
    ratatui::run(|term| {
        let mut app = App::new(cli);
        loop {
            while let Ok(u) = app.rx.try_recv() {
                app.update(u)
            }
            term.draw(|f| app.draw(f))?;
            if event::poll(Duration::from_millis(if app.progress.is_empty() {
                1000
            } else {
                80
            }))? && let event::Event::Key(k) = event::read()?
                && k.kind != KeyEventKind::Release
                && !app.key(k)
            {
                return Ok(());
            }
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    fn snapshot(render: impl FnOnce(&mut Frame)) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(44, 6)).unwrap();
        t.draw(render).unwrap();
        t.backend()
            .buffer()
            .content
            .chunks(44)
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }
    #[test]
    fn learning_tabs() {
        assert_eq!(
            TABS.map(|t| t.0),
            [
                "Source", "Expanded", "AST", "HIR", "Typed", "THIR", "MIR", "CFG"
            ]
        );
        assert_eq!(TABS[HIR].1, "hir");
        assert_eq!(structure(HIR, 0), "hir-tree");
        assert_eq!(structure(THIR, 0), "thir-flat");
        for phase in 0..PHASES.len() {
            assert_eq!(structure(MIR, phase), structure(CFG, phase));
        }
    }
    #[test]
    fn tree_and_inspector_snapshot() {
        let mut a = Arena::default();
        a.add(None, "root", "Crate");
        a.add(Some(0), "items", "Vec");
        a.add(Some(1), "0", "Item");
        a.add(Some(0), "attrs", "Vec");
        a.nodes[1].value = "[1]".into();
        a.nodes[3].value = "[0]".into();
        let mut n = Nav::default();
        n.open.insert(0);
        n.rebuild(&a);
        let rows = snapshot(|f| tree(&a, &mut n, f.area(), f));
        assert_eq!(
            &rows[..3],
            ["▾ root Crate", "├─▸ items Vec  [1]", "└─· attrs Vec  [0]"]
        );
        n.step(1);
        n.inspect(&a);
        let rows = snapshot(|f| tree(&a, &mut n, f.area(), f));
        assert_eq!(&rows[..2], ["▾ items Vec  [1]", "└─· 0 Item"]);
    }
    #[test]
    fn loop_snapshot() {
        let g = Graph {
            name: "spin".into(),
            blocks: vec![crate::model::Block {
                id: 0,
                lines: vec!["bb0".into(), "goto".into()],
                edges: vec![(0, "loop".into())],
            }],
        };
        let mut d = Diagram::default();
        d.layout(&g);
        let rows = snapshot(|f| d.draw(f, f.area(), &g));
        assert_eq!(rows[0], "╭──────────────────────────╮");
        assert!(rows[1].ends_with("◀───────╮"), "{rows:?}");
        assert!(rows[2].ends_with("─loop───╯"), "{rows:?}");
        assert_eq!(d.adjacent(&g, false), vec![0]);
    }
}
