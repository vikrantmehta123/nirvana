use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub type Id = usize;
#[derive(Default, Serialize, Deserialize)]
pub struct Arena {
    pub nodes: Vec<Node>,
    pub types: Vec<String>,
    #[serde(skip)]
    type_ids: std::collections::HashMap<&'static str, usize>,
    pub schema: BTreeMap<String, Vec<String>>,
    pub graphs: Vec<Graph>,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Node {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full: Option<usize>,
    pub field: String,
    pub ty: String,
    pub value: String,
    pub parent: Option<Id>,
    pub children: Vec<Id>,
    pub link: Option<Id>,
    pub loc: Option<Box<Location>>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Location {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub end: usize,
    pub last: usize,
    pub generated: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Graph {
    pub name: String,
    pub blocks: Vec<Block>,
}
#[derive(Serialize, Deserialize)]
pub struct Block {
    pub id: Id,
    pub lines: Vec<String>,
    pub edges: Vec<(usize, String)>,
}
impl Arena {
    pub fn add(&mut self, parent: Option<Id>, field: &str, ty: &str) -> Id {
        let id = self.nodes.len();
        self.nodes.push(Node {
            field: field.into(),
            ty: ty.into(),
            parent,
            ..Default::default()
        });
        if let Some(p) = parent {
            self.nodes[p].children.push(id)
        }
        id
    }
    pub fn type_of(&mut self, id: Id, name: &'static str) {
        let index = *self.type_ids.entry(name).or_insert_with(|| {
            self.types.push(name.into());
            self.types.len() - 1
        });
        self.nodes[id].full = Some(index);
    }
    pub fn summary(&self, id: Id) -> String {
        let n = &self.nodes[id];
        if !n.value.is_empty() {
            return n.value.clone();
        }
        let mut parts = vec![];
        let mut i = id;
        // Follow only the short chain of identifying fields. The inspector
        // always retains the original containers, variants and metadata.
        while let Some(next) = [
            "pointee",
            "name",
            "ident",
            "kind",
            "index",
            "private_use_as_methods_instead",
        ]
        .iter()
        .find_map(|s| self.child(i, s))
        {
            let v = &self.nodes[next];
            if !v.value.is_empty() {
                parts.push(v.value.clone())
            }
            if let Some(ident) = v
                .children
                .iter()
                .find(|&&k| self.nodes[k].ty == "Ident")
                .and_then(|&j| self.child(j, "name"))
            {
                parts.push(self.nodes[ident].value.clone());
            }
            i = next
        }
        parts.join(" · ")
    }
    pub fn child(&self, id: Id, name: &str) -> Option<Id> {
        self.nodes[id]
            .children
            .iter()
            .copied()
            .find(|&i| self.nodes[i].field == name)
    }
    pub fn location(&self, mut i: Id) -> Option<&Location> {
        loop {
            let n = &self.nodes[i];
            if let Some(l) = &n.loc {
                return Some(l);
            }
            if let Some(l) = self
                .child(i, "source_info")
                .and_then(|s| self.child(s, "span"))
                .and_then(|s| self.nodes[s].loc.as_deref())
            {
                return Some(l);
            }
            if let Some(l) = self
                .child(i, "span")
                .and_then(|s| self.nodes[s].loc.as_deref())
            {
                return Some(l);
            }
            i = n.parent?
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_distinguishes_absence_and_empty() {
        let mut a = Arena::default();
        a.add(None, "item", "Item");
        let absent = a.add(Some(0), "tokens", "Option");
        a.nodes[absent].value = "None".into();
        let empty = a.add(Some(0), "attrs", "Vec");
        a.nodes[empty].value = "[0]".into();
        let b: Arena = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
        assert_eq!(b.nodes[0].children, [absent, empty]);
        assert_eq!(b.nodes[b.child(0, "attrs").unwrap()].value, "[0]");
        assert_eq!(b.nodes[b.child(0, "tokens").unwrap()].value, "None");
    }
}
