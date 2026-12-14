mod analysis;
mod editor;
mod inspector;
mod tour;
mod view;

use analysis::{Analysis, Body};
use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode::*, KeyEvent,
        KeyEventKind, KeyModifiers,
    },
    execute,
};
use editor::Editor;
use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    io::{self, IsTerminal},
    sync::mpsc,
    thread,
    time::Duration,
};
use tour::{CHOOSE, LAST, TOUR};

const STAGES: [&str; 9] = [
    "AST", "Expanded", "HIR", "THIR", "MIR", "CFG", "Loans", "Regions", "Report",
];

#[derive(Default)]
struct App {
    source: String,
    original: String,
    filename: String,
    data: Option<Analysis>,
    pending: Option<mpsc::Receiver<io::Result<Analysis>>>,
    error: String,
    lesson: Option<usize>,
    stage: usize,
    body: usize,
    region: usize,
    cursor: usize,
    horizontal: usize,
    source_top: Option<usize>,
    folded: HashSet<usize>,
    history: Vec<usize>,
    route: Vec<(usize, usize)>,
    map: bool,
    from_mir: Option<usize>,
    from_loan: Option<(usize, usize)>,
    rows: Vec<view::Row>,
    editor: Option<Editor>,
    inspector: Option<inspector::Inspector>,
    search: Option<String>,
    query: String,
    help: bool,
    full: bool,
    raw: bool,
    scratch: Option<String>,
}
impl App {
    fn load(&mut self, source: String) {
        self.source = source.clone();
        self.data = None;
        self.error.clear();
        self.rows.clear();
        self.body = 0;
        self.region = 0;
        self.reset();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(analysis::analyze(&source));
        });
    }
    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = "Analysis worker stopped unexpectedly".into(),
            Ok(Err(e)) => self.error = format!("Could not run rustc: {e}"),
            Ok(Ok(data)) => {
                let failed = data.failed;
                self.data = Some(data);
                if failed {
                    self.stage = 8;
                    self.lesson = None;
                }
                if let Some(i) = self.lesson {
                    self.focus_lesson(i)
                } else {
                    self.refresh()
                }
            }
        }
        self.pending = None;
    }
    fn current(&self) -> Option<&Body> {
        self.data.as_ref()?.bodies.get(self.body)
    }
    fn reset(&mut self) {
        self.cursor = 0;
        self.horizontal = 0;
        self.source_top = None;
        self.folded.clear();
        self.history.clear();
        self.route.clear();
        self.map = false;
        self.from_mir = None;
        self.from_loan = None;
        self.query.clear();
        self.raw = false;
    }
    fn lesson(&mut self, i: usize) {
        let source = if i >= 8 { LAST } else { CHOOSE };
        self.full = false;
        self.lesson = Some(i);
        self.stage = TOUR[i].stage;
        if source != self.source || self.data.is_none() {
            self.load(source.into())
        } else {
            self.focus_lesson(i)
        }
    }
    fn focus_lesson(&mut self, i: usize) {
        self.reset();
        self.body = self
            .data
            .as_ref()
            .and_then(|d| {
                d.bodies
                    .iter()
                    .position(|b| b.name == if i >= 7 { "main" } else { "choose" })
            })
            .unwrap_or(0);
        self.region = 0;
        if i == 6
            && let Some(body) = self.current()
        {
            self.region = body
                .regions
                .iter()
                .position(|r| {
                    r.constraints
                        .iter()
                        .any(|c| c.contains(&format!(": {} due to Return", r.id)))
                })
                .unwrap_or(0);
        }
        self.refresh();
        if self.stage == 6 {
            self.issue()
        }
        if let Some(needle) = [
            "Function choose",
            "_print",
            "choose",
            "Borrow",
            "switchInt",
            "",
            "Return",
        ]
        .get(i)
            && !needle.is_empty()
        {
            self.query = needle.to_string();
            self.find(0);
        }
        if i == 9 {
            self.cursor = self
                .rows
                .iter()
                .position(|r| r.line == TOUR[i].line(&self.source))
                .unwrap_or(0)
        }
    }
    fn refresh(&mut self) {
        self.rows = view::rows(self);
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }
    fn issue(&mut self) {
        if let Some(body) = self.current()
            && let Some((_, id)) = body.regions.get(self.region).and_then(|r| r.loan.as_ref())
        {
            self.cursor = body.points.iter().position(|p| p.id == *id).unwrap_or(0);
        }
    }
    fn stage(&mut self, s: usize) {
        let return_to_loan = if s == 7 && self.stage == 6 {
            Some((self.region, self.cursor))
        } else {
            None
        };
        let point = match self.stage {
            4 if self.raw => None,
            4 | 6 => Some(self.cursor),
            5 => self
                .current()
                .and_then(|b| b.blocks.get(self.cursor))
                .map(|b| b.first),
            _ => None,
        };
        self.stage = s;
        self.lesson = None;
        self.reset();
        if s == 5
            && let Some(p) = point
        {
            self.cursor = self
                .current()
                .and_then(|b| b.points.get(p))
                .map_or(0, |p| p.block)
        }
        if s == 4 {
            self.cursor = point.unwrap_or(0)
        }
        self.refresh();
        if let Some(origin) = return_to_loan {
            self.from_loan = Some(origin);
        }
        if s == 6 {
            if let Some(n) = point
                && let Some(b) = self.current()
                && let Some(p) = b.points.get(n)
                && let Some(index) = b
                    .regions
                    .iter()
                    .position(|r| r.loan.as_ref().is_some_and(|(_, id)| id == &p.id))
            {
                self.region = index;
                self.refresh();
            }
            self.issue()
        }
    }
    // All CFG navigation paths save both the block and the selected exit.
    fn visit(&mut self, next: usize) {
        if next != self.cursor && next < self.rows.len() {
            self.route.push((self.cursor, self.horizontal));
            self.cursor = next;
            self.horizontal = 0;
        }
    }
    fn find(&mut self, skip: usize) {
        let query = self.query.to_lowercase();
        if query.is_empty() {
            return;
        }
        for offset in skip..self.rows.len() + skip {
            let n = (self.cursor + offset) % self.rows.len();
            if self.rows[n].text.to_lowercase().contains(&query) {
                if self.stage == 5 {
                    self.visit(n)
                } else {
                    self.cursor = n;
                    self.horizontal = 0;
                }
                self.source_top = None;
                return;
            }
        }
    }
    fn follow(&mut self) {
        if self.stage < 4 {
            if let Some(row) = self.rows.get(self.cursor)
                && let Some(id) = row.tree_id
            {
                if !self.folded.remove(&id) {
                    self.folded.insert(id);
                }
                self.refresh();
            }
        } else if self.stage == 5 {
            if let Some(body) = self.current()
                && let Some(block) = body.blocks.get(self.cursor)
                && let Some((_, id)) = block.edges.get(self.horizontal)
                && let Some(next) = body.blocks.iter().position(|b| b.id == *id)
            {
                self.visit(next);
            }
        } else if self.stage == 7 {
            if let Some(target) = self.rows.get(self.cursor).and_then(|r| r.target) {
                self.history.push(self.region);
                self.region = target;
                self.cursor = 0;
                self.horizontal = 0;
                self.refresh();
            }
        } else if self.stage == 4 {
            let origin = (!self.raw).then_some(self.cursor);
            self.stage(5);
            self.from_mir = origin;
        } else if self.stage == 6 {
            self.from_loan = Some((self.region, self.cursor));
            self.stage(7)
        }
    }

    fn key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == Char('c') {
            return true;
        }
        if let Some(details) = &mut self.inspector {
            if matches!(key.code, Esc | Char('i' | 'q')) {
                self.inspector = None
            } else {
                details.key(key.code)
            }
            return false;
        }
        if self.help {
            self.help = false;
            return false;
        }
        if let Some(editor) = &mut self.editor {
            match key.code {
                Esc => self.editor = None,
                F(5) | Char('s') if key.code == F(5) || ctrl => {
                    let source = self.editor.take().unwrap().text;
                    self.lesson = None;
                    self.stage = 4;
                    self.scratch = Some(source.clone());
                    self.load(source);
                }
                _ => editor.key(key),
            }
            return false;
        }
        if let Some(query) = &mut self.search {
            match key.code {
                Esc => self.search = None,
                Enter => {
                    self.query = self.search.take().unwrap();
                    self.find(0);
                }
                Backspace => {
                    query.pop();
                }
                Char(c) => query.push(c),
                _ => {}
            }
            return false;
        }
        if key.code == Char('q') {
            return true;
        }
        if key.code == Char('?') {
            self.help = true;
            return false;
        }
        if self.pending.is_some() {
            return false;
        }
        if self.stage == 5
            && (matches!(key.code, Backspace | Char('\u{7f}' | '\u{8}'))
                || (ctrl && key.code == Char('h')))
        {
            if let Some((block, edge)) = self.route.pop() {
                self.cursor = block;
                self.horizontal = edge;
                self.source_top = None;
            } else if let Some(point) = self.from_mir.take() {
                self.stage(4);
                self.cursor = point;
            }
            return false;
        }
        let len = self.rows.len();
        let edges = self
            .current()
            .and_then(|b| b.blocks.get(self.cursor))
            .map_or(0, |b| b.edges.len());
        match key.code {
            Char('1'..='9') => {
                if let Char(c) = key.code {
                    self.stage(c as usize - '1' as usize)
                }
            }
            Tab => self.stage((self.stage + 1) % 9),
            BackTab => self.stage((self.stage + 8) % 9),
            Char('i') => self.inspector = inspector::Inspector::open(self),
            Char('t') => self.lesson(0),
            Char('n') | Char(' ') if self.lesson.is_some() => {
                let n = self.lesson.unwrap() + 1;
                if n < TOUR.len() {
                    self.lesson(n)
                } else {
                    self.lesson = None;
                }
            }
            Char('p') if self.lesson.is_some() => {
                self.lesson(self.lesson.unwrap().saturating_sub(1))
            }
            Char('0') => {
                self.lesson = None;
                self.stage = 4;
                self.load(self.original.clone())
            }
            Char('e') => {
                self.editor = Some(Editor::new(self.source.clone()));
                self.full = false;
            }
            Char('d') if self.scratch.is_some() => {
                self.lesson = None;
                self.stage = 4;
                self.load(self.scratch.clone().unwrap());
            }
            Char('r') if self.stage == 4 => {
                self.raw = !self.raw;
                self.cursor = 0;
                self.horizontal = 0;
                self.refresh();
            }
            Char('f') => self.full = !self.full,
            Char('/') => self.search = Some(String::new()),
            Char('.') => self.find(1),
            Char('b' | 'B') => {
                let n = self.data.as_ref().map_or(0, |d| d.bodies.len());
                if n > 0 {
                    self.cursor = 0;
                    self.body = (self.body + if key.code == Char('b') { 1 } else { n - 1 }) % n;
                    self.region = 0;
                    self.stage(if (4..8).contains(&self.stage) {
                        self.stage
                    } else {
                        4
                    });
                }
            }
            Char('[' | ']') if matches!(self.stage, 6 | 7) => {
                let n = self.current().map_or(0, |b| b.regions.len());
                if n > 0 {
                    self.region = (self.region + if key.code == Char(']') { 1 } else { n - 1 }) % n;
                    self.reset();
                    self.refresh();
                    if self.stage == 6 {
                        self.issue()
                    }
                }
            }
            Char('g') if self.stage == 5 => self.map = !self.map,
            Enter | Esc if self.map => self.map = false,
            Enter => self.follow(),
            Backspace if self.stage == 7 && self.history.is_empty() && self.from_loan.is_some() => {
                let (region, cursor) = self.from_loan.take().unwrap();
                self.region = region;
                self.stage = 6;
                self.cursor = cursor;
                self.horizontal = 0;
                self.refresh();
            }
            Backspace if self.stage == 7 => {
                if let Some(n) = self.history.pop() {
                    self.region = n;
                    self.cursor = 0;
                    self.refresh();
                }
            }
            Char('J' | 'K') => {
                let top = self.source_top.unwrap_or(0);
                self.source_top = Some(if key.code == Char('J') {
                    (top + 3).min(self.source.lines().count().saturating_sub(1))
                } else {
                    top.saturating_sub(3)
                });
                return false;
            }
            Up | Char('k') if self.map => self.visit(self.cursor.saturating_sub(1)),
            Down | Char('j') if self.map => self.visit(self.cursor + 1),
            Up | Char('k') if self.stage == 5 => {
                self.horizontal = self.horizontal.saturating_sub(1)
            }
            Down | Char('j') if self.stage == 5 => {
                self.horizontal = (self.horizontal + 1).min(edges.saturating_sub(1))
            }
            Left | Char('h') if self.stage == 5 => {
                self.visit(self.cursor.saturating_sub(1));
            }
            Right | Char('l') if self.stage == 5 => {
                self.visit(self.cursor + 1);
            }
            Up | Char('k') => self.cursor = self.cursor.saturating_sub(1),
            Down | Char('j') => self.cursor += 1,
            Left | Char('h') => self.horizontal = self.horizontal.saturating_sub(8),
            Right | Char('l') => self.horizontal = (self.horizontal + 8).min(65535),
            Home | End | PageDown | PageUp => {
                let target = match key.code {
                    Home => 0,
                    End => len,
                    PageDown => self.cursor + 10,
                    _ => self.cursor.saturating_sub(10),
                }
                .min(len.saturating_sub(1));
                if self.stage == 5 {
                    self.visit(target)
                } else {
                    self.cursor = target;
                    self.horizontal = 0
                }
            }
            Esc => {
                self.lesson = None;
                self.full = false;
                self.query.clear();
            }
            _ => {}
        }
        self.source_top = None;
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        false
    }
}
struct PasteGuard;
impl Drop for PasteGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
    }
}
pub fn run(path: Option<OsString>) -> io::Result<()> {
    let mut app = App::default();
    if let Some(path) = path {
        app.original = fs::read_to_string(&path)?;
        app.filename = path.to_string_lossy().into_owned();
        app.stage = 4;
    } else {
        app.original = CHOOSE.into();
        app.filename = "choose.rs".into();
        app.lesson = Some(0);
    }
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        return Err(io::Error::other(
            "Explorer requires an interactive terminal. Use nirvana --help for text exports.",
        ));
    }
    app.load(app.original.clone());
    let mut terminal = ratatui::try_init()?;
    let result = (|| {
        execute!(io::stdout(), EnableBracketedPaste)?;
        let _guard = PasteGuard;
        loop {
            app.poll();
            terminal.draw(|frame| view::draw(frame, &app))?;
            if app.pending.is_some() && !event::poll(Duration::from_millis(80))? {
                continue;
            }
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release && app.key(key) => break,
                Event::Paste(s) => {
                    if let Some(e) = &mut app.editor {
                        e.insert(&s)
                    }
                }
                _ => {}
            }
        }
        Ok(())
    })();
    ratatui::restore();
    // Allow the worker to remove its private directory even on early quit.
    if let Some(rx) = app.pending {
        let _ = rx.recv();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(a: &App, width: u16, height: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(width, height)).unwrap();
        t.draw(|f| view::draw(f, a)).unwrap();
        t.backend()
            .buffer()
            .content
            .chunks(width as usize)
            .map(|line| line.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
    #[test]
    fn editor_moves_across_utf8_and_cancels() {
        let mut e = Editor::new("".into());
        e.insert("λ字\r\nabc");
        e.key(Up.into());
        assert_eq!(e.position(), (0, 3));
        e.key(Backspace.into());
        assert_eq!(e.text, "λ\nabc");
        e.key(Down.into());
        e.key(Delete.into());
        assert_eq!(e.text, "λ\nac");
        let mut a = App {
            source: "fn main() {}".into(),
            ..Default::default()
        };
        a.key(Char('e').into());
        a.key(Char('q').into());
        a.key(Esc.into());
        assert_eq!(a.source, "fn main() {}");
    }
    #[test]
    fn responsive_layout() {
        let a = App::default();
        assert!(screen(&a, 50, 10).contains("Resize"));
        assert!(screen(&a, 80, 24).contains("NIRVANA"));
    }
    #[test]
    #[ignore = "requires nightly rustc"]
    fn live_tour() {
        let mut a = App::default();
        for (i, step) in TOUR.iter().enumerate() {
            a.lesson(i);
            while a.pending.is_some() {
                thread::sleep(Duration::from_millis(20));
                a.poll()
            }
            let data = a.data.as_ref().expect(&a.error);
            assert!(!data.failed, "{}", data.diagnostics);
            for tree in &data.trees {
                assert!(
                    tree.is_ok(),
                    "{}",
                    tree.as_ref().err().unwrap_or(&String::new())
                )
            }
            assert_eq!(a.stage, step.stage);
            assert!(!a.rows.is_empty());
            let rendered = screen(&a, 120, 32);
            assert!(rendered.contains(step.title));
            assert!(screen(&a, 80, 24).contains("LIFETIMES"));
            if i <= 5 {
                let original = a.cursor;
                a.key(Char('i').into());
                let inspector = a.inspector.as_ref().unwrap();
                assert!(!inspector.fields.is_empty());
                if i == 0 {
                    assert!(
                        inspector
                            .fields
                            .iter()
                            .any(|f| f.text.starts_with("id: NodeId"))
                    );
                    assert!(
                        inspector
                            .fields
                            .iter()
                            .any(|f| f.text == "ident: choose#0,")
                    );
                    assert!(!inspector.fields.iter().any(|f| f.text == "ident: main#0,"));
                }
                assert!(screen(&a, 80, 24).contains("Inspect"));
                a.key(Esc.into());
                assert_eq!(a.cursor, original);
                assert_eq!(a.lesson, Some(i));
            }
            if i == 5 {
                assert!(rendered.contains("true"));
                assert!(rendered.contains("false"));
                assert!(rendered.contains("bb3"));
                a.key(Down.into());
                a.key(Enter.into());
                assert_ne!(a.cursor, 0);
                a.key(Backspace.into());
                assert_eq!((a.cursor, a.horizontal), (0, 1));
                for key in [Right, End, PageDown, Char('l')] {
                    a.key(key.into());
                    assert_ne!(a.cursor, 0);
                    a.key(Backspace.into());
                    assert_eq!((a.cursor, a.horizontal), (0, 1));
                }
                a.key(Char('g').into());
                a.key(Down.into());
                a.key(Enter.into());
                assert!(!a.map);
                a.key(KeyEvent::new(Char('h'), KeyModifiers::CONTROL));
                assert_eq!((a.cursor, a.horizontal), (0, 1));
            } else if i == 6 {
                assert!(a.rows[a.cursor].text.contains("Return"));
                let old = a.region;
                a.key(Enter.into());
                assert_ne!(a.region, old);
                a.key(Backspace.into());
                assert_eq!(a.region, old);
                a.key(Backspace.into());
                assert_eq!(a.stage, 6);
                assert_eq!(a.region, 0);
            } else if i == 7 || i == 8 {
                assert!(a.rows[a.cursor].text.starts_with('◆'));
                assert_eq!(a.rows[a.cursor].line, step.line(&a.source));
                let region = a.region;
                a.key(Char(']').into());
                assert_ne!(a.region, region);
                a.key(Char('[').into());
                assert_eq!(a.region, region);
                if i == 8 {
                    let body = a.current().unwrap();
                    let mutation = body
                        .points
                        .iter()
                        .find(|p| p.line == TOUR[9].line(&a.source) && p.op.contains("mut "))
                        .unwrap();
                    assert!(!body.regions[a.region].contains(mutation));
                }
            }
        }
        a.stage(0);
        let len = a.rows.len();
        a.follow();
        assert_eq!(a.rows.len(), 1);
        a.follow();
        assert_eq!(a.rows.len(), len);
        a.stage(4);
        a.key(Down.into());
        a.key(Enter.into());
        assert_eq!(a.stage, 5);
        a.key(Backspace.into());
        assert_eq!((a.stage, a.cursor), (4, 1));
        a.key(Char('r').into());
        assert!(a.rows[0].text.contains("MIR for"));
    }
    #[test]
    #[ignore = "requires nightly rustc"]
    fn dangling_reference_report() {
        let bad = analysis::analyze(include_str!("../../tests/fixtures/dangling.rs")).unwrap();
        assert!(bad.failed);
        assert!(bad.diagnostics.contains("E0597"));
        assert!(bad.error_line.is_some());
    }

    #[test]
    #[ignore = "requires nightly rustc"]
    fn library_and_diagnostics() {
        let lib = analysis::analyze("pub fn id(s: &str) -> &str { s }").unwrap();
        assert!(!lib.failed);
        assert_eq!(lib.bodies[0].name, "id");
        let bad = analysis::analyze("fn main() { let x = ; }").unwrap();
        assert!(bad.failed);
        assert_eq!(bad.error_line, Some(1));
        assert!(!bad.diagnostics.is_empty());
    }
}
