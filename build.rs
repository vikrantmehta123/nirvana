use std::process::Command;
fn main() {
    let rustc = |arg| {
        String::from_utf8(
            Command::new(std::env::var_os("RUSTC").unwrap())
                .arg(arg)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
    };
    assert!(
        rustc("-Vv").contains("commit-hash: a27f10be2667d9e20097e243fd5e9c25c6b5c7fe"),
        "requires nightly-2026-12-14"
    );
    let root = rustc("--print=sysroot");
    let root = root.trim();
    println!("cargo:rustc-env=SYSROOT={root}");
    println!("cargo:rustc-link-search=native={root}/lib");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{root}/lib");
}
