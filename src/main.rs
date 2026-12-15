#![feature(rustc_private)]

extern crate rustc_ast;
extern crate rustc_ast_pretty;
extern crate rustc_driver;
extern crate rustc_interface;
extern crate rustc_span;

mod ast_visitor;
mod tui;

use std::{env, io};

use rustc_driver::{Callbacks, Compilation, catch_fatal_errors, compiler_entrypoint};
use rustc_interface::interface::Compiler;

struct AstCallback<'a> {
    filename: &'a str,
    result: Option<io::Result<()>>,
}

impl Callbacks for AstCallback<'_> {
    fn after_crate_root_parsing(
        &mut self,
        compiler: &Compiler,
        krate: &mut rustc_ast::Crate,
    ) -> Compilation {
        if compiler.sess.dcx().has_errors().is_none() {
            // Keep the original nodes and rustc's session available for on-demand inspection.
            let ast = ast_visitor::collect(krate, compiler.sess.source_map(), self.filename);
            self.result = Some(tui::run(&ast));
        }
        Compilation::Stop
    }
}

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let filename = args.next().unwrap_or_else(|| "sample.rs".into());
    if args.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: nirvana [file.rs]",
        ));
    }

    let path = env::current_dir()?.join(&filename);
    let input = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "input path is not UTF-8"))?;
    let mut callback = AstCallback {
        filename: &filename,
        result: None,
    };
    let args = ["nirvana".into(), "--edition=2024".into(), input.into()];
    catch_fatal_errors(|| compiler_entrypoint(&args, &mut callback))
        .map_err(|_| io::Error::other("rustc could not parse the input"))?;
    callback
        .result
        .unwrap_or_else(|| Err(io::Error::other("rustc could not parse the input")))
}
