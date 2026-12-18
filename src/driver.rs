use crate::reflect::Capture;
use rustc_driver::{Callbacks, Compilation};
use rustc_interface::interface::Compiler;
use rustc_middle::ty::TyCtxt;
use std::{fs, path::PathBuf};
pub struct Driver(PathBuf, Arena);
impl Driver {
    fn save(&self, name: &str, c: &Capture) {
        self.write(name, &c.a)
    }
    fn write(&self, name: &str, a: &Arena) {
        let p = self.0.join(name);
        use std::io::Write;
        let mut file = std::io::BufWriter::new(fs::File::create(p.with_extension("tmp")).unwrap());
        serde_json::to_writer(&mut file, a).unwrap();
        file.flush().unwrap();
        fs::rename(p.with_extension("tmp"), p).unwrap();
    }
}
impl Callbacks for Driver {
    fn config(&mut self, cfg: &mut rustc_interface::interface::Config) {
        cfg.override_queries = Some(|_, providers| {
            providers.queries.mir_built = |t, key| {
                let b = (rustc_interface::DEFAULT_QUERY_PROVIDERS.queries.mir_built)(t, key);
                let name = t.def_path_str(key);
                record(t, &BUILT, "Built", |c| body(c, &name, &b.borrow()));
                b
            };
            providers.queries.mir_promoted = |t, key| {
                let result = (rustc_interface::DEFAULT_QUERY_PROVIDERS
                    .queries
                    .mir_promoted)(t, key);
                let name = t.def_path_str(key);
                record(t, &ANALYSIS, "Analysis", |c| {
                    body(c, &name, &result.0.borrow())
                });
                result
            };
            providers.queries.thir_body = |t, key| {
                let result = (rustc_interface::DEFAULT_QUERY_PROVIDERS.queries.thir_body)(t, key);
                if let Ok((b, root)) = result {
                    let name = t.def_path_str(key);
                    record(t, &THIR, "THIR", |c| {
                        let id = c.put(Some(0), &name, &*b.borrow());
                        c.put(Some(id), "root", &root);
                        resolve(
                            &mut c.a,
                            id,
                            &["arms", "blocks", "exprs", "stmts", "params"],
                        );
                    });
                }
                result
            };
        });
    }

    fn after_analysis<'tcx>(&mut self, _: &Compiler, t: TyCtxt<'tcx>) -> Compilation {
        let mut c = Capture::new(t.sess.source_map());
        c.a.add(None, "Optimized / CTFE", "MIR");
        for &d in t.mir_keys(()) {
            let name = t.def_path_str(d);
            if let Some(pair) = t.trivial_const(d) {
                c.put(Some(0), &name, &pair);
                continue;
            }
            if t.is_const_fn(d) {
                if !matches!(t.constness(d), hir::Constness::Const { always: true }) {
                    body(&mut c, &name, t.optimized_mir(d));
                }
                body(&mut c, &format!("{name} CTFE"), t.mir_for_ctfe(d));
            } else {
                body(
                    &mut c,
                    &name,
                    t.instance_mir(ty::InstanceKind::Item(d.to_def_id())),
                );
            }
            for (j, b) in t.promoted_mir(d).iter().enumerate() {
                body(&mut c, &format!("{name} promoted {j}"), b)
            }
        }
        self.save("mir", &c);
        drop(c);
        let mut c = Capture::new(t.sess.source_map());
        c.tcx = Some(t);
        c.a.add(None, "Stable MIR", "rustc_public");
        use rustc_public::CrateDef;
        let result = rustc_public::rustc_internal::run(t, || {
            for item in rustc_public::all_local_items().iter() {
                if let Some(b) = item.body() {
                    c.seen.clear();
                    c.put(Some(0), &item.name().to_string(), &b);
                }
            }
        });
        if let Err(e) = result {
            eprintln!("{e:?}")
        } else {
            self.save("stable-mir", &c)
        }
        Compilation::Stop
    }
    fn after_crate_root_parsing(
        &mut self,
        compiler: &Compiler,
        k: &mut rustc_ast::Crate,
    ) -> Compilation {
        let mut c = Capture::new(compiler.sess.source_map());
        c.a.add(None, "parsed", "Source files");
        c.put(Some(0), "crate root", k);
        self.save("ast-tree", &c);
        self.1 = c.a;
        Compilation::Continue
    }
    fn after_expansion<'tcx>(&mut self, _: &Compiler, t: TyCtxt<'tcx>) -> Compilation {
        let mut c = Capture::new(t.sess.source_map());
        c.put(None, "expanded", &*t.resolver_for_lowering().1.borrow());
        self.save("ast-tree,expanded", &c);
        drop(c);
        let mut modules = Modules(vec![]);
        rustc_ast::visit::Visitor::visit_crate(&mut modules, &t.resolver_for_lowering().1.borrow());
        let parsed = std::mem::take(&mut self.1);
        if !modules.0.is_empty() {
            let psess = rustc_session::parse::ParseSess::new();
            let mut files = Capture::new(psess.source_map());
            files.a = parsed;
            let mut seen = std::collections::HashSet::new();
            for pos in modules.0 {
                let file = t.sess.source_map().lookup_source_file(pos);
                if !seen.insert(file.start_pos) {
                    continue;
                }
                let name = file.name.prefer_local_unconditionally().to_string();
                let Some(src) = &file.src else {
                    files.a.add(Some(0), &name, "source unavailable");
                    continue;
                };
                // Reuse the exact source loaded by expansion, including #[path].
                // A separate ParseSess keeps attribute IDs and diagnostics isolated.
                let parser = rustc_parse::new_parser_from_source_str(
                    &psess,
                    file.name.clone(),
                    src.as_ref().clone(),
                    rustc_parse::lexer::StripTokens::ShebangAndFrontmatter,
                );
                let mut parser = match parser {
                    Ok(p) => p,
                    Err(errors) => {
                        for error in errors {
                            error.cancel()
                        }
                        files.a.add(Some(0), &name, "lexer error");
                        continue;
                    }
                };
                match parser.parse_crate_mod() {
                    Ok(module) => {
                        files.seen.clear();
                        files.put(Some(0), &name, &module);
                    }
                    Err(e) => {
                        e.cancel();
                        files.a.add(Some(0), &name, "parser error");
                    }
                }
            }
            self.save("ast-tree", &files);
        }
        let mut c = hir(t);
        let mut targets = std::collections::HashMap::new();
        for node in &c.a.nodes {
            if node.ty == "HirId"
                && node.field == "hir_id"
                && let Some(parent) = node.parent
                && c.a.nodes[parent].ty != "BodyId"
            {
                targets.entry(node.value.clone()).or_insert(parent);
            }
        }
        for node in &mut c.a.nodes {
            if node.ty == "HirId"
                && let Some(&id) = targets.get(&node.value)
                && Some(id) != node.parent
            {
                node.link = Some(id)
            }
        }
        self.save("hir-tree", &c);
        for d in t.hir_body_owners() {
            if t.has_typeck_results(d) {
                Types {
                    c: &mut c,
                    results: t.typeck(d),
                }
                .visit_body(t.hir_body_owned_by(d));
            }
        }
        self.save("hir,typed", &c);
        Compilation::Continue
    }
}
use rustc_hir::{
    self as hir,
    intravisit::{self, Visitor},
};
struct Types<'a, 'b, 'tcx> {
    c: &'a mut Capture<'b>,
    results: &'tcx rustc_middle::ty::TypeckResults<'tcx>,
}
impl<'tcx> Visitor<'tcx> for Types<'_, '_, 'tcx> {
    fn visit_pat(&mut self, pat: &'tcx hir::Pat<'tcx>) {
        let key = (
            std::any::type_name::<hir::Pat>(),
            std::ptr::from_ref(pat).addr(),
            size_of_val(pat),
        );
        if let Some(&i) = self.c.seen.get(&key) {
            let p = Some(self.c.a.add(Some(i), "typeck", "TypeckResults"));
            let id = pat.hir_id;
            self.c.put(p, "node_type", &self.results.node_type_opt(id));
            self.c
                .put(p, "binding_mode", &self.results.pat_binding_modes().get(id));
            self.c
                .put(p, "adjustments", &self.results.pat_adjustments().get(id));
        }
        intravisit::walk_pat(self, pat)
    }
    fn visit_expr(&mut self, e: &'tcx hir::Expr<'tcx>) {
        let key = (
            std::any::type_name::<hir::Expr>(),
            std::ptr::from_ref(e).addr(),
            size_of_val(e),
        );
        if let Some(&i) = self.c.seen.get(&key) {
            let id = e.hir_id;
            let r = self.results;
            let p = Some(self.c.a.add(Some(i), "typeck", "TypeckResults"));
            self.c.put(p, "node_type", &r.node_type_opt(id));
            self.c.put(p, "args", &r.node_args_opt(id));
            self.c.put(p, "adjustments", &r.expr_adjustments(e));
            self.c
                .put(p, "type_dependent_def", &r.type_dependent_def(id));
        }
        stacker::maybe_grow(128 * 1024, 2 * 1024 * 1024, || {
            intravisit::walk_expr(self, e)
        })
    }
}
fn hir<'t>(t: TyCtxt<'t>) -> Capture<'t> {
    let mut c = Capture::new(t.sess.source_map());
    let root = c.a.add(None, "HIR", "owners");
    for d in std::iter::once(hir::def_id::CRATE_DEF_ID).chain(
        t.hir_crate_items(())
            .owners()
            .map(|o| o.def_id)
            .filter(|d| *d != hir::def_id::CRATE_DEF_ID),
    ) {
        if let Some(nodes) = t.opt_hir_owner_nodes(d) {
            let owner = hir::OwnerId { def_id: d };
            let i = c.a.add(Some(root), &t.def_path_str(d), "Owner");
            c.put(Some(i), "owner_id", &owner);
            c.put(Some(i), "root", &t.hir_owner_node(owner));
            c.put(Some(i), "bodies", &nodes.bodies);
            c.put(Some(i), "nodes", &nodes.nodes);
            c.put(Some(i), "trait_map", &t.in_scope_traits_map(owner));
            c.put(Some(i), "opt_hash", &nodes.opt_hash);
            let attrs = c.a.add(Some(i), "attrs", "AttributeMap");
            for local_id in nodes.nodes.indices() {
                let a = t.hir_attrs(hir::HirId { owner, local_id });
                if !a.is_empty() {
                    c.put(Some(attrs), &format!("{local_id:?}"), &a);
                }
            }
        }
    }
    c
}
use crate::model::*;
use std::sync::Mutex;
static THIR: Mutex<Option<Arena>> = Mutex::new(None);
fn record(t: TyCtxt<'_>, store: &Mutex<Option<Arena>>, name: &str, f: impl FnOnce(&mut Capture)) {
    let mut guard = store.lock().unwrap();
    let mut c = Capture::new(t.sess.source_map());
    if let Some(a) = guard.take() {
        c.a = a
    } else {
        c.a.add(None, name, "bodies");
    }
    f(&mut c);
    *guard = Some(c.a)
}
fn resolve(a: &mut Arena, body: Id, fields: &[&str]) {
    let mut refs = std::collections::HashMap::new();
    for field in fields {
        if let Some(id) = a.child(body, field) {
            for &j in &a.nodes[id].children {
                refs.insert(a.nodes[j].field.clone(), j);
            }
        }
    }
    let mut pending = vec![body];
    while let Some(id) = pending.pop() {
        let n = &mut a.nodes[id];
        if id != body && n.ty == "Body" {
            continue;
        }
        pending.extend(n.children.iter().copied());
        if matches!(
            n.ty.as_str(),
            "ArmId"
                | "BlockId"
                | "ExprId"
                | "StmtId"
                | "ParamId"
                | "Local"
                | "BasicBlock"
                | "SourceScope"
        ) {
            n.link = refs.get(&n.value).copied()
        }
    }
}
pub fn run(dir: PathBuf) -> std::process::ExitCode {
    let mut d = Driver(dir, Arena::default());
    let code = rustc_driver::catch_with_exit_code(|| {
        rustc_driver::compiler_entrypoint(&std::env::args().collect::<Vec<_>>(), &mut d)
    });
    for (name, store) in [
        ("thir-flat", &THIR),
        ("built", &BUILT),
        ("analysis", &ANALYSIS),
    ] {
        if let Some(a) = store.lock().unwrap().take() {
            d.write(name, &a)
        }
    }
    code
}
static BUILT: Mutex<Option<Arena>> = Mutex::new(None);
static ANALYSIS: Mutex<Option<Arena>> = Mutex::new(None);
use rustc_middle::{mir, ty};
fn body(c: &mut Capture, name: &str, b: &mir::Body<'_>) {
    c.seen.clear();
    let i = c.put(Some(0), name, b);
    index_body(c, i, name, b);
}
fn index_body(c: &mut Capture, i: Id, name: &str, b: &mir::Body<'_>) {
    c.a.nodes[i].value = format!("{:?}", b.phase);
    resolve(
        &mut c.a,
        i,
        &["basic_blocks", "local_decls", "source_scopes"],
    );
    let list = c.a.child(i, "basic_blocks").unwrap();
    let mut blocks = Vec::new();
    for (bb, data) in b.basic_blocks.iter_enumerated() {
        let mut lines = vec![format!(
            "{bb:?}{}",
            if data.is_cleanup { " (cleanup)" } else { "" }
        )];
        lines.extend(data.statements.iter().map(|s| format!("{:?}", s.kind)));
        let term = &data.terminator;
        lines.push(format!("{:?}", term.kind));
        let labels = term.kind.fmt_successor_labels();
        let edges = term
            .successors()
            .enumerate()
            .map(|(n, target)| {
                (
                    target.index(),
                    labels.get(n).map_or(String::new(), |s| s.to_string()),
                )
            })
            .collect();
        blocks.push(Block {
            id: c.a.nodes[list].children[bb.index()],
            lines,
            edges,
        });
    }
    c.a.graphs.push(Graph {
        name: name.into(),
        blocks,
    });
    // Coroutine drop bodies have independent bb0 and _0 namespaces.
    if let Some(co) = b.coroutine.as_deref() {
        let option = c.a.child(i, "coroutine").unwrap();
        let info =
            c.a.child(c.a.child(option, "0").unwrap(), "pointee")
                .unwrap();
        for (field, nested) in [
            ("coroutine_drop", &co.coroutine_drop),
            ("coroutine_drop_async", &co.coroutine_drop_async),
            ("coroutine_drop_proxy_async", &co.coroutine_drop_proxy_async),
        ] {
            if let Some(drop) = nested {
                let opt = c.a.child(info, field).unwrap();
                let id = c.a.child(opt, "0").unwrap();
                index_body(c, id, &format!("{name}::{field}"), drop)
            }
        }
    }
}

// Expansion discovers out-of-line modules. Keep the parsed crate's Unloaded
// variants intact and expose the additional pre-expansion parses as siblings.
struct Modules(Vec<rustc_span::BytePos>);
impl<'a> rustc_ast::visit::Visitor<'a> for Modules {
    fn visit_item(&mut self, item: &'a rustc_ast::Item) {
        use rustc_ast::{Inline, ItemKind, ModKind};
        if let ItemKind::Mod(
            _,
            _,
            ModKind::Loaded(
                _,
                Inline::No {
                    had_parse_error: Ok(()),
                },
                spans,
            ),
        ) = &item.kind
        {
            self.0.push(spans.inner_span.lo())
        }
        rustc_ast::visit::walk_item(self, item)
    }
}
