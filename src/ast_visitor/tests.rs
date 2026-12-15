use rustc_ast::Crate;
use rustc_driver::{Callbacks, Compilation, compiler_entrypoint};
use rustc_interface::interface::Compiler;

const INPUT: &str = "tests/fixtures/borrows.rs";

#[derive(Default)]
struct Coverage {
    checked: bool,
}

impl Callbacks for Coverage {
    fn after_crate_root_parsing(&mut self, compiler: &Compiler, krate: &mut Crate) -> Compilation {
        let ast = super::collect(krate, compiler.sess.source_map(), INPUT);
        let nodes = &ast.nodes;
        for (parent, child, detail) in [
            ("Generics", "GenericParam", "Lifetime 'a"),
            ("WherePredicate", "GenericBound", "Outlives 'b"),
            ("GenericArgs", "GenericArg", "Lifetime"),
            ("GenericArg", "Lifetime", "'a"),
            ("FnRetTy", "Ty", "Path Option<&'b u8>"),
            ("Param", "Pat", "Missing"),
            ("Pat", "PatField", "data"),
            ("Expr", "CaptureBy", "Value"),
            ("Expr", "Label", "'scan"),
            ("Ty", "AnonConst", "3"),
            ("Expr", "Receiver", "bytes"),
            ("Expr", "Expr", "Index"),
            ("Stmt", "Expr", "AssignOp +="),
            ("Local", "Pat", "Tuple (head, _)"),
        ] {
            assert!(
                nodes.iter().any(|node| {
                    node.kind.name() == child
                        && node.detail == detail
                        && node
                            .parent
                            .is_some_and(|id| nodes[id].kind.name() == parent)
                }),
                "missing {parent} -> {child} {detail}"
            );
        }

        for context in ["Ref", "Bound", "GenericArg"] {
            assert!(
                nodes.iter().any(|node| node.kind.name() == "Lifetime"
                    && node
                        .fields
                        .iter()
                        .any(|f| f.name == "context" && f.value == context)),
                "missing lifetime context {context}"
            );
        }
        self.checked = true;
        Compilation::Stop
    }
}

#[test]
fn displays_borrowing_syntax_and_unnamed_parameters() {
    let mut coverage = Coverage::default();
    let args = ["nirvana".into(), "--edition=2024".into(), INPUT.into()];
    compiler_entrypoint(&args, &mut coverage);
    assert!(coverage.checked);
}
