// Compiled separately by the installed nightly, only when the normal typed
// printer refuses to produce output. This file uses unstable compiler APIs.
#![feature(rustc_private)]

extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_hir_analysis;
extern crate rustc_hir_pretty as pretty;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_mir_build;

use rustc_driver::{Callbacks, Compilation};
use rustc_interface::interface::Compiler;
use rustc_middle::ty::TyCtxt;
use rustc_mir_build::thir::print::thir_tree;

// Use rustc's HIR printer and annotate expressions with their types before
// implicit adjustments. THIR shows the operations that implement adjustments.
struct Types<'tcx>(TyCtxt<'tcx>);

impl pretty::PpAnn for Types<'_> {
    fn nested(&self, state: &mut pretty::State<'_>, node: pretty::Nested) {
        let hir = &self.0 as &dyn rustc_hir::intravisit::HirTyCtxt<'_>;
        pretty::PpAnn::nested(&hir, state, node);
    }

    fn pre(&self, state: &mut pretty::State<'_>, node: pretty::AnnNode<'_>) {
        if let pretty::AnnNode::Expr(_) = node {
            state.popen();
        }
    }

    fn post(&self, state: &mut pretty::State<'_>, node: pretty::AnnNode<'_>) {
        if let pretty::AnnNode::Expr(expr) = node {
            let owner = expr.hir_id.owner.def_id;
            if self.0.has_typeck_results(owner) {
                let ty = self.0.typeck(owner).expr_ty(expr);
                state.s.space();
                state.s.word(format!("as {ty}"));
            }
            state.pclose();
        }
    }
}

fn print_typed_hir(tcx: TyCtxt<'_>) {
    let map = tcx.sess.source_map();
    let file = tcx.sess.io.input.file_name(tcx.sess);
    let source = map.get_source_file(&file).expect("input file");
    let text = source.src.as_deref().expect("input source").clone();
    let hir = tcx.dep_graph.with_ignore(|| {
        pretty::print_crate(
            map,
            tcx.hir_root_module(),
            file,
            text,
            &|id| tcx.hir_attrs(id),
            &Types(tcx),
        )
    });
    print!("{hir}");
}

struct PrintBody {
    typed_hir: bool,
}

impl Callbacks for PrintBody {
    fn after_expansion<'tcx>(&mut self, _: &Compiler, tcx: TyCtxt<'tcx>) -> Compilation {
        // Request type checking and THIR, then stop before full MIR analysis.
        rustc_hir_analysis::check_crate(tcx);
        tcx.dcx().abort_if_errors();
        if self.typed_hir {
            print_typed_hir(tcx);
            return Compilation::Stop;
        }
        for owner in tcx.hir_body_owners() {
            println!("{owner:?}:\n{}\n", thir_tree(tcx, owner));
        }
        Compilation::Stop
    }
}

fn main() {
    let mut args: Vec<_> = std::env::args().collect();
    let typed_hir = args.remove(1) == "typed";
    rustc_driver::compiler_entrypoint(&args, &mut PrintBody { typed_hir });
}
