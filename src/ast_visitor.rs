use std::fmt::Debug;

use rustc_ast::ast::{
    AnonConst, Arm, AssocItem, AttrVec, Attribute, Block, BorrowKind, ByRef, CaptureBy, Crate,
    Expr, ExprField, ExprKind, FieldDef, FnDecl, FnRetTy, ForeignItem, GenericArg, GenericArgs,
    GenericBound, GenericParam, GenericParamKind, Generics, Item, Label, Lifetime, Local,
    LocalKind, MacCall, Mutability, NodeId, Param, Pat, PatField, PatKind, Path, PathSegment, Stmt,
    StmtKind, Ty, TyKind, UseTree, UseTreeKind, Variant, VariantData, WherePredicate,
    WherePredicateKind,
};
use rustc_ast::visit::{self, AssocCtxt, BoundKind, FnKind, LifetimeCtxt, Visitor};
use rustc_ast_pretty::pprust;
use rustc_span::source_map::SourceMap;
use rustc_span::{RemapPathScopeComponents, Span};

/// Display rows borrow the original AST and use their own indices because rustc's node IDs
/// can still be unassigned at this stage.
pub struct Ast<'ast> {
    pub nodes: Vec<Node<'ast>>,
}

pub struct Node<'ast> {
    pub kind: NodeKind,
    pub detail: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub fields: Vec<Field>,
    original: &'ast dyn Debug,
}

impl Node<'_> {
    pub fn debug_dump(&self) -> String {
        format!("{:#?}", self.original)
    }
}

pub enum NodeKind {
    Syntax(&'static str),
    Literal,
}

impl NodeKind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Syntax(name) => name,
            Self::Literal => "Lit",
        }
    }
}

pub struct Field {
    pub name: &'static str,
    pub value: String,
    pub children: Vec<Field>,
}

impl Field {
    fn new(name: &'static str, value: impl ToString) -> Self {
        Self {
            name,
            value: value.to_string(),
            children: Vec::new(),
        }
    }
}

pub fn collect<'ast>(krate: &'ast Crate, source: &SourceMap, filename: &str) -> Ast<'ast> {
    let mut collector = Collector {
        source,
        nodes: Vec::new(),
        parent: None,
    };
    collector.record(
        krate,
        "Crate",
        filename,
        vec![
            Field::new("id", krate.id),
            collector.span(krate.spans.inner_span),
            Field::new("placeholder", krate.is_placeholder),
        ],
        |collector| collector.visit_crate(krate),
    );
    Ast {
        nodes: collector.nodes,
    }
}

struct Collector<'a, 'ast> {
    source: &'a SourceMap,
    nodes: Vec<Node<'ast>>,
    parent: Option<usize>,
}

impl<'ast> Collector<'_, 'ast> {
    fn record(
        &mut self,
        original: &'ast dyn Debug,
        name: &'static str,
        detail: impl Into<String>,
        fields: Vec<Field>,
        walk: impl FnOnce(&mut Self),
    ) {
        self.record_node(
            original,
            NodeKind::Syntax(name),
            detail.into(),
            fields,
            walk,
        );
    }

    fn record_node(
        &mut self,
        original: &'ast dyn Debug,
        kind: NodeKind,
        detail: String,
        fields: Vec<Field>,
        walk: impl FnOnce(&mut Self),
    ) {
        let index = self.nodes.len();
        let parent = self.parent.replace(index);
        self.nodes.push(Node {
            original,
            kind,
            detail,
            parent,
            children: Vec::new(),
            fields,
        });
        if let Some(parent) = parent {
            self.nodes[parent].children.push(index);
        }
        walk(self);
        self.parent = parent;
    }

    fn span(&self, span: Span) -> Field {
        if span.is_dummy() {
            return Field::new("span", "unavailable");
        }

        let location = self
            .source
            .span_to_string(span, RemapPathScopeComponents::DIAGNOSTICS);
        Field {
            name: "span",
            value: location,
            children: vec![
                Field::new("start byte", span.lo().0),
                Field::new("end byte", span.hi().0),
            ],
        }
    }

    fn metadata(&self, id: NodeId, span: Span) -> Vec<Field> {
        vec![Field::new("id", id), self.span(span)]
    }

    fn snippet(&self, span: Span) -> Option<String> {
        // Labels only need a compact source excerpt.
        if span.is_dummy() || span.hi().0.saturating_sub(span.lo().0) > 96 {
            return None;
        }

        let source = self.source.span_to_snippet(span).ok()?;
        let excerpt = source.trim();
        if excerpt.is_empty() || excerpt.contains(['\n', '\r']) {
            return None;
        }
        Some(excerpt.replace('\t', "    "))
    }

    fn kind_label(&self, kind: &str, span: Span) -> String {
        match self.snippet(span) {
            Some(source) => format!("{kind} {source}"),
            None => kind.to_owned(),
        }
    }

    fn syntax(
        &mut self,
        original: &'ast dyn Debug,
        name: &'static str,
        id: NodeId,
        span: Span,
        walk: impl FnOnce(&mut Self),
    ) {
        self.record(
            original,
            name,
            self.snippet(span).unwrap_or_default(),
            self.metadata(id, span),
            walk,
        );
    }
}

impl<'ast> Visitor<'ast> for Collector<'_, 'ast> {
    fn visit_item(&mut self, item: &'ast Item) {
        let kind = item.kind.descr();
        let ident = item.kind.ident();
        let detail =
            ident.map_or_else(|| kind.to_owned(), |ident| format!("{kind} {}", ident.name));
        let visibility = pprust::vis_to_string(&item.vis);
        let mut fields = self.metadata(item.id, item.span);
        fields.push(Field::new("kind", kind));
        if let Some(ident) = ident {
            fields.push(Field::new("name", ident.name));
        }
        fields.push(Field::new(
            "visibility",
            if visibility.is_empty() {
                "inherited"
            } else {
                visibility.trim()
            },
        ));
        let tokens = item.tokens.as_ref().map_or_else(
            || "none".to_owned(),
            |tokens| pprust::tts_to_string(&tokens.to_token_stream()),
        );
        fields.push(Field::new("tokens", tokens));
        self.record(item, "Item", detail, fields, |this| {
            visit::walk_item(this, item)
        });
    }

    fn visit_fn(&mut self, kind: FnKind<'ast>, _attrs: &AttrVec, span: Span, id: NodeId) {
        if let FnKind::Fn(context, _, function) = &kind {
            let name = function.ident.name.to_string();
            let mut fields = self.metadata(id, span);
            fields.push(Field::new("name", &name));
            fields.push(Field::new("context", format!("{context:?}")));
            fields.push(Field::new(
                "defaultness",
                format!("{:?}", function.defaultness),
            ));
            self.record(*function, "Fn", name, fields, |this| {
                visit::walk_fn(this, kind)
            });
        } else {
            visit::walk_fn(self, kind);
        }
    }

    fn visit_assoc_item(&mut self, item: &'ast AssocItem, context: AssocCtxt) {
        self.syntax(item, "AssocItem", item.id, item.span, |this| {
            visit::walk_assoc_item(this, item, context);
        });
    }

    fn visit_foreign_item(&mut self, item: &'ast ForeignItem) {
        self.syntax(item, "ForeignItem", item.id, item.span, |this| {
            visit::walk_item(this, item);
        });
    }

    fn visit_block(&mut self, block: &'ast Block) {
        let mut fields = self.metadata(block.id, block.span);
        fields.push(Field::new("rules", format!("{:?}", block.rules)));
        self.record(block, "Block", "", fields, |this| {
            visit::walk_block(this, block)
        });
    }

    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        let mut fields = self.metadata(stmt.id, stmt.span);
        fields.push(Field::new(
            "kind",
            match stmt.kind {
                StmtKind::Let(_) => "Let",
                StmtKind::Item(_) => "Item",
                StmtKind::Expr(_) => "Expr",
                StmtKind::Semi(_) => "Semi",
                StmtKind::Empty => "Empty",
                StmtKind::MacCall(_) => "MacCall",
            },
        ));
        fields.push(Field::new(
            "trailing semicolon",
            stmt.has_trailing_semicolon(),
        ));
        self.record(stmt, "Stmt", stmt.kind.descr(), fields, |this| {
            visit::walk_stmt(this, stmt)
        });
    }

    fn visit_local(&mut self, local: &'ast Local) {
        let kind = match local.kind {
            LocalKind::Decl => "Decl",
            LocalKind::Init(_) => "Init",
            LocalKind::InitElse(..) => "InitElse",
        };
        let detail = format!("{kind} {}", pprust::pat_to_string(&local.pat));
        let mut fields = self.metadata(local.id, local.span);
        fields.push(Field::new("kind", kind));
        fields.push(Field::new("explicit type", local.ty.is_some()));
        fields.push(Field::new("has initializer", local.kind.init().is_some()));
        self.record(local, "Local", detail, fields, |this| {
            visit::walk_local(this, local)
        });
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        let mut fields = self.metadata(expr.id, expr.span);
        let kind = expr_kind(&expr.kind);
        fields.push(Field::new("kind", kind));
        let detail = match &expr.kind {
            ExprKind::Binary(op, ..) => {
                fields.push(Field::new("operator", op.node.as_str()));
                format!("Binary {}", op.node.as_str())
            }
            ExprKind::Unary(op, ..) => {
                fields.push(Field::new("operator", op.as_str()));
                format!("Unary {}", op.as_str())
            }
            ExprKind::MethodCall(call) => {
                fields.push(Field::new("method", call.seg.ident.name));
                format!("MethodCall .{}()", call.seg.ident.name)
            }
            ExprKind::Lit(literal) => {
                fields.push(Field {
                    name: "literal",
                    value: format!("{:?}", literal.kind),
                    children: vec![
                        Field::new("symbol", literal.symbol),
                        Field::new(
                            "suffix",
                            literal
                                .suffix
                                .map_or_else(|| "none".to_owned(), |suffix| suffix.to_string()),
                        ),
                    ],
                });
                self.record_node(
                    expr,
                    NodeKind::Literal,
                    self.snippet(expr.span).unwrap_or_default(),
                    fields,
                    |this| visit::walk_expr(this, expr),
                );
                return;
            }
            ExprKind::Path(_, path) => format!("Path {}", pprust::path_to_string(path)),
            ExprKind::AssignOp(op, ..) => {
                fields.push(Field::new("operator", op.node.as_str()));
                format!("AssignOp {}", op.node.as_str())
            }
            ExprKind::Field(_, ident) => {
                fields.push(Field::new("field", ident.name));
                format!("Field .{}", ident.name)
            }
            ExprKind::Range(_, _, limits) => {
                fields.push(Field::new("limits", limits.as_str()));
                format!("Range {}", limits.as_str())
            }
            ExprKind::AddrOf(kind, mutability, _) => {
                fields.push(Field::new("borrow kind", format!("{kind:?}")));
                fields.push(Field::new("mutability", mutability_name(*mutability)));
                let borrow = self.snippet(expr.span).unwrap_or_else(|| match kind {
                    BorrowKind::Ref => mutability.ref_prefix_str().trim_end().into(),
                    BorrowKind::Raw => format!("&raw {}", mutability.ptr_str()),
                    BorrowKind::Pin => format!("&pin {}", mutability.ptr_str()),
                });
                format!("AddrOf {borrow}")
            }
            _ => kind.to_owned(),
        };
        self.record(expr, "Expr", detail, fields, |this| {
            visit::walk_expr(this, expr)
        });
    }

    fn visit_pat(&mut self, pat: &'ast Pat) {
        let mut fields = self.metadata(pat.id, pat.span);
        let kind = pat_kind(&pat.kind);
        fields.push(Field::new("kind", kind));
        if let PatKind::Ref(_, _, mutability) = &pat.kind {
            fields.push(Field::new("mutability", mutability_name(*mutability)));
        }
        if let PatKind::Ident(mode, ident, subpattern) = &pat.kind {
            fields.push(Field::new("name", ident.name));
            fields.push(Field::new("subpattern", subpattern.is_some()));
            fields.push(Field::new("by reference", matches!(mode.0, ByRef::Yes(..))));
            fields.push(Field::new("binding mutability", mutability_name(mode.1)));
            if let ByRef::Yes(_, mutability) = mode.0 {
                fields.push(Field::new(
                    "reference mutability",
                    mutability_name(mutability),
                ));
            }
        }
        let detail = if matches!(pat.kind, PatKind::Missing) {
            kind.to_owned()
        } else {
            self.kind_label(kind, pat.span)
        };
        self.record(pat, "Pat", detail, fields, |this| {
            visit::walk_pat(this, pat)
        });
    }

    fn visit_expr_field(&mut self, field: &'ast ExprField) {
        let mut fields = self.metadata(field.id, field.span);
        fields.push(Field::new("shorthand", field.is_shorthand));
        self.record(
            field,
            "ExprField",
            field.ident.name.to_string(),
            fields,
            |this| {
                visit::walk_expr_field(this, field);
            },
        );
    }

    fn visit_ty(&mut self, ty: &'ast Ty) {
        let kind = ty_kind(&ty.kind);
        let mut fields = self.metadata(ty.id, ty.span);
        fields.push(Field::new("kind", kind));
        match &ty.kind {
            TyKind::Ref(lifetime, _, mutability) | TyKind::PinnedRef(lifetime, _, mutability) => {
                fields.push(Field::new("mutability", mutability_name(*mutability)));
                fields.push(Field::new(
                    "lifetime",
                    lifetime.map_or_else(|| "elided".to_owned(), |lt| lt.to_string()),
                ));
            }
            TyKind::Ptr(_, mutability) => {
                fields.push(Field::new("mutability", mutability_name(*mutability)))
            }
            TyKind::Tup(types) => fields.push(Field::new("elements", types.len())),
            _ => {}
        }
        self.record(ty, "Ty", self.kind_label(kind, ty.span), fields, |this| {
            visit::walk_ty(this, ty);
        });
    }

    fn visit_param(&mut self, param: &'ast Param) {
        // Function pointer and Fn trait inputs can have no pattern to pretty-print.
        let detail = match param.pat.kind {
            PatKind::Missing => "(unnamed)".to_owned(),
            _ => pprust::pat_to_string(&param.pat),
        };
        self.record(
            param,
            "Param",
            detail,
            self.metadata(param.id, param.span),
            |this| {
                visit::walk_param(this, param);
            },
        );
    }

    fn visit_fn_ret_ty(&mut self, output: &'ast FnRetTy) {
        let kind = match output {
            FnRetTy::Default(_) => "Default",
            FnRetTy::Ty(_) => "Ty",
        };
        self.record(
            output,
            "FnRetTy",
            kind,
            vec![Field::new("kind", kind), self.span(output.span())],
            |this| visit::walk_fn_ret_ty(this, output),
        );
    }

    fn visit_fn_decl(&mut self, declaration: &'ast FnDecl) {
        let fields = vec![Field::new("parameters", declaration.inputs.len())];
        self.record(declaration, "FnDecl", "", fields, |this| {
            visit::walk_fn_decl(this, declaration);
        });
    }

    fn visit_generics(&mut self, generics: &'ast Generics) {
        if generics.params.is_empty() && generics.where_clause.is_empty() {
            return;
        }
        self.record(
            generics,
            "Generics",
            "",
            vec![self.span(generics.span)],
            |this| {
                visit::walk_generics(this, generics);
            },
        );
    }

    fn visit_where_predicate(&mut self, predicate: &'ast WherePredicate) {
        let kind = match predicate.kind {
            WherePredicateKind::BoundPredicate(_) => "BoundPredicate",
            WherePredicateKind::RegionPredicate(_) => "RegionPredicate",
        };
        let mut fields = self.metadata(predicate.id, predicate.span);
        fields.push(Field::new("kind", kind));
        self.record(
            predicate,
            "WherePredicate",
            self.kind_label(kind, predicate.span),
            fields,
            |this| {
                visit::walk_where_predicate(this, predicate);
            },
        );
    }

    fn visit_generic_args(&mut self, args: &'ast GenericArgs) {
        let kind = match args {
            GenericArgs::AngleBracketed(_) => "AngleBracketed",
            GenericArgs::Parenthesized(_) => "Parenthesized",
            GenericArgs::ParenthesizedElided(_) => "ParenthesizedElided",
        };
        self.record(
            args,
            "GenericArgs",
            self.kind_label(kind, args.span()),
            vec![Field::new("kind", kind), self.span(args.span())],
            |this| visit::walk_generic_args(this, args),
        );
    }

    fn visit_generic_arg(&mut self, arg: &'ast GenericArg) {
        let kind = match arg {
            GenericArg::Lifetime(_) => "Lifetime",
            GenericArg::Type(_) => "Type",
            GenericArg::Const(_) => "Const",
        };
        self.record(
            arg,
            "GenericArg",
            kind,
            vec![Field::new("kind", kind), self.span(arg.span())],
            |this| visit::walk_generic_arg(this, arg),
        );
    }

    fn visit_param_bound(&mut self, bound: &'ast GenericBound, context: BoundKind) {
        let kind = match bound {
            GenericBound::Trait(_) => "Trait",
            GenericBound::Outlives(_) => "Outlives",
            GenericBound::Use(..) => "Use",
        };
        self.record(
            bound,
            "GenericBound",
            self.kind_label(kind, bound.span()),
            vec![
                Field::new("kind", kind),
                Field::new("context", format!("{context:?}")),
                self.span(bound.span()),
            ],
            |this| visit::walk_param_bound(this, bound),
        );
    }

    fn visit_generic_param(&mut self, param: &'ast GenericParam) {
        let kind = match param.kind {
            GenericParamKind::Lifetime => "Lifetime",
            GenericParamKind::Type { .. } => "Type",
            GenericParamKind::Const { .. } => "Const",
        };
        let mut fields = self.metadata(param.id, param.span());
        fields.push(Field::new("kind", kind));
        fields.push(Field::new("name", param.ident.name));
        fields.push(Field::new("bounds", param.bounds.len()));
        self.record(
            param,
            "GenericParam",
            format!("{kind} {}", param.ident.name),
            fields,
            |this| {
                visit::walk_generic_param(this, param);
            },
        );
    }

    fn visit_lifetime(&mut self, lifetime: &'ast Lifetime, context: LifetimeCtxt) {
        let mut fields = self.metadata(lifetime.id, lifetime.ident.span);
        fields.push(Field::new("context", format!("{context:?}")));
        self.record(lifetime, "Lifetime", lifetime.to_string(), fields, |this| {
            visit::walk_lifetime(this, lifetime);
        });
    }

    fn visit_path(&mut self, path: &'ast Path) {
        self.record(
            path,
            "Path",
            pprust::path_to_string(path),
            vec![self.span(path.span)],
            |this| visit::walk_path(this, path),
        );
    }

    fn visit_path_segment(&mut self, segment: &'ast PathSegment) {
        self.record(
            segment,
            "PathSegment",
            segment.ident.name.to_string(),
            self.metadata(segment.id, segment.ident.span),
            |this| {
                visit::walk_path_segment(this, segment);
            },
        );
    }

    fn visit_use_tree(&mut self, tree: &'ast UseTree) {
        let kind = match tree.kind {
            UseTreeKind::Simple(_) => "Simple",
            UseTreeKind::Nested { .. } => "Nested",
            UseTreeKind::Glob(_) => "Glob",
        };
        let mut fields = vec![Field::new("kind", kind)];
        if let UseTreeKind::Simple(Some(alias)) = tree.kind {
            fields.push(Field::new("alias", alias.name));
        }
        self.record(tree, "UseTree", kind, fields, |this| {
            visit::walk_use_tree(this, tree)
        });
    }

    fn visit_method_receiver_expr(&mut self, receiver: &'ast Expr) {
        self.record(
            receiver,
            "Receiver",
            self.snippet(receiver.span).unwrap_or_default(),
            vec![self.span(receiver.span)],
            |this| this.visit_expr(receiver),
        );
    }

    fn visit_capture_by(&mut self, capture: &'ast CaptureBy) {
        let kind = match capture {
            CaptureBy::Value { .. } => "Value",
            CaptureBy::Ref => "Ref",
            CaptureBy::Use { .. } => "Use",
        };
        self.record(
            capture,
            "CaptureBy",
            kind,
            vec![Field::new("kind", kind)],
            |this| visit::walk_capture_by(this, capture),
        );
    }

    fn visit_label(&mut self, label: &'ast Label) {
        self.record(
            label,
            "Label",
            label.ident.name.to_string(),
            vec![self.span(label.ident.span)],
            |this| visit::walk_label(this, label),
        );
    }

    fn visit_anon_const(&mut self, constant: &'ast AnonConst) {
        self.syntax(
            constant,
            "AnonConst",
            constant.id,
            constant.value.span,
            |this| visit::walk_anon_const(this, constant),
        );
    }

    fn visit_pat_field(&mut self, field: &'ast PatField) {
        let mut fields = self.metadata(field.id, field.span);
        fields.push(Field::new("shorthand", field.is_shorthand));
        self.record(
            field,
            "PatField",
            field.ident.name.to_string(),
            fields,
            |this| visit::walk_pat_field(this, field),
        );
    }

    fn visit_variant_data(&mut self, data: &'ast VariantData) {
        let kind = match data {
            VariantData::Struct { .. } => "Struct",
            VariantData::Tuple(..) => "Tuple",
            VariantData::Unit(_) => "Unit",
        };
        self.record(
            data,
            "VariantData",
            kind,
            vec![
                Field::new("kind", kind),
                Field::new("fields", data.fields().len()),
            ],
            |this| visit::walk_variant_data(this, data),
        );
    }

    fn visit_arm(&mut self, arm: &'ast Arm) {
        self.record(arm, "Arm", "", self.metadata(arm.id, arm.span), |this| {
            visit::walk_arm(this, arm);
        });
    }

    fn visit_variant(&mut self, variant: &'ast Variant) {
        self.record(
            variant,
            "Variant",
            variant.ident.name.to_string(),
            self.metadata(variant.id, variant.span),
            |this| {
                visit::walk_variant(this, variant);
            },
        );
    }

    fn visit_field_def(&mut self, field: &'ast FieldDef) {
        let detail = field
            .ident
            .map_or_else(String::new, |ident| ident.name.to_string());
        self.record(
            field,
            "FieldDef",
            detail,
            self.metadata(field.id, field.span),
            |this| {
                visit::walk_field_def(this, field);
            },
        );
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        let mut fields = vec![self.span(attribute.span)];
        fields.push(Field::new("style", format!("{:?}", attribute.style)));
        let detail = self.snippet(attribute.span).unwrap_or_default();
        self.record(attribute, "Attribute", detail, fields, |this| {
            visit::walk_attribute(this, attribute)
        });
    }

    fn visit_mac_call(&mut self, call: &'ast MacCall) {
        let detail = format!("{}!", pprust::path_to_string(&call.path));
        let mut fields = vec![self.span(call.span())];
        fields.push(Field::new(
            "arguments",
            pprust::tts_to_string(&call.args.tokens),
        ));
        self.record(call, "MacCall", detail, fields, |this| {
            visit::walk_mac(this, call)
        });
    }
}

fn mutability_name(mutability: Mutability) -> &'static str {
    match mutability {
        Mutability::Mut => "mutable",
        Mutability::Not => "immutable",
    }
}

fn ty_kind(kind: &TyKind) -> &'static str {
    match kind {
        TyKind::Slice(..) => "Slice",
        TyKind::Array(..) => "Array",
        TyKind::Ptr(..) => "Ptr",
        TyKind::Ref(..) => "Ref",
        TyKind::PinnedRef(..) => "PinnedRef",
        TyKind::FnPtr(..) => "FnPtr",
        TyKind::UnsafeBinder(..) => "UnsafeBinder",
        TyKind::Never => "Never",
        TyKind::Tup(..) => "Tup",
        TyKind::Path(..) => "Path",
        TyKind::TraitObject(..) => "TraitObject",
        TyKind::ImplTrait(..) => "ImplTrait",
        TyKind::Paren(..) => "Paren",
        TyKind::Infer => "Infer",
        TyKind::ImplicitSelf => "ImplicitSelf",
        TyKind::MacCall(..) => "MacCall",
        TyKind::CVarArgs => "CVarArgs",
        TyKind::Pat(..) => "Pat",
        TyKind::FieldOf(..) => "FieldOf",
        TyKind::View(..) => "View",
        TyKind::Gca(..) => "Gca",
        TyKind::Dummy => "Dummy",
        TyKind::Err(..) => "Err",
    }
}

fn pat_kind(kind: &PatKind) -> &'static str {
    match kind {
        PatKind::Missing => "Missing",
        PatKind::Wild => "Wild",
        PatKind::Ident(..) => "Ident",
        PatKind::Struct(..) => "Struct",
        PatKind::TupleStruct(..) => "TupleStruct",
        PatKind::Or(..) => "Or",
        PatKind::Path(..) => "Path",
        PatKind::Tuple(..) => "Tuple",
        PatKind::Deref(..) => "Deref",
        PatKind::Ref(..) => "Ref",
        PatKind::Expr(..) => "Expr",
        PatKind::Range(..) => "Range",
        PatKind::Slice(..) => "Slice",
        PatKind::Rest => "Rest",
        PatKind::Never => "Never",
        PatKind::Guard(..) => "Guard",
        PatKind::Paren(..) => "Paren",
        PatKind::MacCall(..) => "MacCall",
        PatKind::Err(..) => "Err",
    }
}

fn expr_kind(kind: &ExprKind) -> &'static str {
    match kind {
        ExprKind::Array(..) => "Array",
        ExprKind::ConstBlock(..) => "ConstBlock",
        ExprKind::Call(..) => "Call",
        ExprKind::MethodCall(..) => "MethodCall",
        ExprKind::Tup(..) => "Tup",
        ExprKind::Binary(..) => "Binary",
        ExprKind::Unary(..) => "Unary",
        ExprKind::Move(..) => "Move",
        ExprKind::Lit(..) => "Lit",
        ExprKind::Cast(..) => "Cast",
        ExprKind::Type(..) => "Type",
        ExprKind::Let(..) => "Let",
        ExprKind::If(..) => "If",
        ExprKind::While(..) => "While",
        ExprKind::ForLoop(..) => "ForLoop",
        ExprKind::Loop(..) => "Loop",
        ExprKind::Match(..) => "Match",
        ExprKind::Closure(..) => "Closure",
        ExprKind::Block(..) => "Block",
        ExprKind::Gen(..) => "Gen",
        ExprKind::Await(..) => "Await",
        ExprKind::Use(..) => "Use",
        ExprKind::TryBlock(..) => "TryBlock",
        ExprKind::Assign(..) => "Assign",
        ExprKind::AssignOp(..) => "AssignOp",
        ExprKind::Field(..) => "Field",
        ExprKind::Index(..) => "Index",
        ExprKind::Range(..) => "Range",
        ExprKind::Underscore => "Underscore",
        ExprKind::Path(..) => "Path",
        ExprKind::AddrOf(..) => "AddrOf",
        ExprKind::Break(..) => "Break",
        ExprKind::Continue(..) => "Continue",
        ExprKind::Ret(..) => "Ret",
        ExprKind::InlineAsm(..) => "InlineAsm",
        ExprKind::OffsetOf(..) => "OffsetOf",
        ExprKind::RawHandle(..) => "RawHandle",
        ExprKind::MacCall(..) => "MacCall",
        ExprKind::Struct(..) => "Struct",
        ExprKind::Repeat(..) => "Repeat",
        ExprKind::Paren(..) => "Paren",
        ExprKind::Try(..) => "Try",
        ExprKind::Yield(..) => "Yield",
        ExprKind::Yeet(..) => "Yeet",
        ExprKind::Become(..) => "Become",
        ExprKind::IncludedBytes(..) => "IncludedBytes",
        ExprKind::FormatArgs(..) => "FormatArgs",
        ExprKind::UnsafeBinderCast(..) => "UnsafeBinderCast",
        ExprKind::Gca(..) => "Gca",
        ExprKind::Rescope(..) => "Rescope",
        ExprKind::Err(..) => "Err",
        ExprKind::Dummy => "Dummy",
    }
}

#[cfg(test)]
mod tests;
