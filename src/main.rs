#![recursion_limit = "1024"]
#![feature(
    rustc_private,
    type_info,
    ptr_metadata,
    specialization,
    const_heap,
    core_intrinsics
)]
#![allow(incomplete_features, internal_features)]
extern crate indexmap;
extern crate rustc_ast;
extern crate rustc_data_structures;
extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_index;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_parse;
extern crate rustc_public;
extern crate rustc_session;
extern crate rustc_span;
extern crate rustc_type_ir;
extern crate smallvec;
extern crate thin_vec;
mod cargo;
mod graph;
mod nav;
mod session;
mod ui;
extern crate rustc_lexer;
mod driver;
mod model;
mod reflect;
use clap::Parser;
use std::{env, process::ExitCode};
fn main() -> ExitCode {
    if let Some(dir) = env::var_os("RUSTVIZ_CAPTURE") {
        return driver::run(dir.into());
    }
    if env::var_os("RUSTVIZ_WRAPPER").is_some() {
        return cargo::wrapper();
    }
    let cli = cargo::Cli::parse();
    let result = if let Some(path) = &cli.dump {
        session::dump(&cli, path)
    } else {
        ui::run(cli)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
