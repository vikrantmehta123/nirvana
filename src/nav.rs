use crate::model::*;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Nav {
    pub projection: HashMap<Id, Vec<Id>>,
    pub parents: HashMap<Id, Id>,
    pub selected: Id,
    pub rows: Vec<(Id, usize)>,
    positions: Vec<usize>,
    pub open: HashSet<Id>,
    pub focus: Vec<Id>,
    pub back: Vec<(Id, Vec<Id>)>,
    pub x: usize,
    pub top: usize,
    pub query: String,
}
impl Nav {
    pub fn children<'a>(&'a self, a: &'a Arena, i: Id) -> &'a [Id] {
        if self.focus.is_empty()
            && let Some(v) = self.projection.get(&i)
        {
            return v;
        }
        &a.nodes[i].children
    }
    pub fn parent(&self, a: &Arena, i: Id) -> Option<Id> {
        if self.focus.is_empty()
            && let Some(&p) = self.parents.get(&i)
        {
            return Some(p);
        }
        a.nodes[i].parent
    }
    pub fn hierarchy(&mut self, a: &Arena) {
        for &b in &a.nodes[0].children {
            let Some(root) = a.child(b, "root") else {
                continue;
            };
            let mut todo = vec![root];
            let mut seen = HashSet::new();
            while let Some(i) = todo.pop() {
                if !seen.insert(i) {
                    continue;
                }
                let n = &a.nodes[i];
                if matches!(
                    n.ty.as_str(),
                    "ArmId" | "BlockId" | "ExprId" | "StmtId" | "ParamId"
                ) && let Some(j) = n.link
                    && !seen.contains(&j)
                {
                    self.projection.insert(i, vec![j]);
                    self.parents.insert(j, i);
                    todo.push(j);
                } else {
                    todo.extend(&n.children)
                }
            }
            let mut children = vec![root];
            for &v in &a.nodes[b].children {
                if v == root {
                    continue;
                }
                if a.nodes[v].ty == "IndexVec" {
                    let rest: Vec<_> = a.nodes[v]
                        .children
                        .iter()
                        .copied()
                        .filter(|i| !self.parents.contains_key(i))
                        .collect();
                    if rest.is_empty() {
                        continue;
                    }
                    self.projection.insert(v, rest);
                }
                children.push(v);
            }
            self.projection.insert(b, children);
        }
    }

    pub fn rebuild(&mut self, a: &Arena) {
        self.rows.clear();
        self.positions.resize(a.nodes.len(), 0);
        if a.nodes.is_empty() {
            return;
        }
        let mut stack = vec![(*self.focus.last().unwrap_or(&0), 0)];
        while let Some((i, d)) = stack.pop() {
            self.positions[i] = self.rows.len();
            self.rows.push((i, d));
            if self.open.contains(&i) {
                stack.extend(self.children(a, i).iter().rev().map(|&x| (x, d + 1)))
            }
        }
    }
    pub fn at(&self) -> usize {
        self.positions.get(self.selected).copied().unwrap_or(0)
    }
    pub fn step(&mut self, n: isize) {
        if !self.rows.is_empty() {
            self.selected = self.rows[self.at().saturating_add_signed(n).min(self.rows.len() - 1)].0
        }
    }
    pub fn toggle(&mut self, a: &Arena) {
        let i = self.selected;
        if self.children(a, i).is_empty() {
            return;
        }
        if !self.open.remove(&i) {
            self.open.insert(i);
        }
        self.rebuild(a)
    }
    pub fn subtree(&mut self, a: &Arena, all: bool, expand: bool) {
        let mut stack = vec![if all {
            *self.focus.last().unwrap_or(&0)
        } else {
            self.selected
        }];
        self.selected = stack[0];
        while let Some(i) = stack.pop() {
            let ch = self.children(a, i);
            if !ch.is_empty() {
                stack.extend(ch);
                if expand {
                    self.open.insert(i);
                } else {
                    self.open.remove(&i);
                }
            }
        }
        self.rebuild(a)
    }
    pub fn jump(&mut self, a: &Arena, to: Id) {
        self.back
            .push((self.selected, std::mem::take(&mut self.focus)));
        self.reveal(a, to);
    }
    fn reveal(&mut self, a: &Arena, to: Id) {
        let mut it = self.parent(a, to);
        while let Some(p) = it {
            self.open.insert(p);
            it = self.parent(a, p)
        }
        self.selected = to;
        self.rebuild(a);
        // A THIR index collection can be hidden by the root-expression
        // projection. Reveal its original fields if a search lands there.
        if !self.rows.iter().any(|x| x.0 == to) {
            self.focus.push(to);
            self.open.insert(to);
            self.rebuild(a)
        }
    }
    pub fn undo(&mut self, a: &Arena) {
        if let Some((i, f)) = self.back.pop() {
            self.focus = f;
            self.reveal(a, i)
        }
    }
    pub fn inspect(&mut self, a: &Arena) {
        if self.focus.is_empty() {
            self.focus.push(self.selected);
            self.open.insert(self.selected);
        } else {
            let i = self.focus[0];
            self.focus.clear();
            self.reveal(a, i);
        }
        self.rebuild(a)
    }
    pub fn enter(&mut self, a: &Arena) {
        let i = self.selected;
        if let Some(to) = a.nodes[i].link {
            self.jump(a, to)
        } else if !self.focus.is_empty()
            && self.focus.last() != Some(&i)
            && !a.nodes[i].children.is_empty()
        {
            self.focus.push(i);
            self.open.insert(i);
            self.rebuild(a)
        } else {
            self.toggle(a)
        }
    }
    pub fn escape(&mut self, a: &Arena) {
        if let Some(i) = self.focus.pop() {
            self.reveal(a, i)
        }
    }
    pub fn sibling(&mut self, a: &Arena, n: isize) {
        let i = self.selected;
        if self.focus.last() == Some(&i) {
            return;
        }
        if let Some(p) = self.parent(a, i) {
            let v = self.children(a, p);
            if let Some(j) = v
                .iter()
                .position(|&x| x == i)
                .and_then(|j| j.checked_add_signed(n))
                .and_then(|j| v.get(j))
            {
                self.selected = *j
            }
        }
    }
    pub fn search(&mut self, a: &Arena, forward: bool) {
        let q = self.query.to_lowercase();
        let len = a.nodes.len();
        for j in 1..=len {
            let i = (self.selected + if forward { j } else { len - j }) % len;
            let n = &a.nodes[i];
            if [&n.ty, &n.field, &n.value]
                .iter()
                .any(|s| s.to_lowercase().contains(&q))
            {
                self.jump(a, i);
                break;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_and_links() {
        let mut a = Arena::default();
        a.add(None, "", "root");
        a.add(Some(0), "a", "Expr");
        a.add(Some(1), "id", "ID");
        a.add(Some(0), "b", "ref");
        a.nodes[3].link = Some(2);
        let mut n = Nav::default();
        n.subtree(&a, true, true);
        assert_eq!(n.rows, [(0, 0), (1, 1), (2, 2), (3, 1)]);
        n.step(1);
        n.inspect(&a);
        assert_eq!(n.rows, [(1, 0), (2, 1)]);
        n.escape(&a);
        n.sibling(&a, 1);
        n.enter(&a);
        assert_eq!(n.selected, 2);
        n.undo(&a);
        assert_eq!(n.selected, 3);
    }

    #[test]
    fn deep_navigation_is_iterative() {
        let mut a = Arena::default();
        a.add(None, "root", "root");
        for i in 0..20_000 {
            a.add(Some(i), "child", "Expr");
        }
        let mut nav = Nav::default();
        nav.subtree(&a, true, true);
        assert_eq!(nav.rows.last(), Some(&(20_000, 20_000)));
        nav.step(20_000);
        assert_eq!(nav.at(), 20_000);
        nav.subtree(&a, true, false);
        assert_eq!(nav.rows, [(0, 0)]);
    }

    #[test]
    fn hierarchy_resolves_a_shared_expression_once() {
        let mut a = Arena::default();
        a.add(None, "THIR", "bodies");
        a.add(Some(0), "main", "Thir");
        a.add(Some(1), "exprs", "IndexVec");
        a.add(Some(2), "e0", "Expr");
        a.add(Some(2), "e1", "Expr");
        for field in ["lhs", "rhs"] {
            let id = a.add(Some(4), field, "ExprId");
            a.nodes[id].link = Some(3)
        }
        let root = a.add(Some(1), "root", "ExprId");
        a.nodes[root].link = Some(4);
        let mut nav = Nav::default();
        nav.hierarchy(&a);
        nav.subtree(&a, true, true);
        assert_eq!(nav.rows.iter().filter(|x| x.0 == 3).count(), 1);
        assert_eq!(nav.parent(&a, 4), Some(root));
        nav.selected = 1;
        nav.inspect(&a);
        assert_eq!(nav.children(&a, 1), [2, root]);
    }
}
