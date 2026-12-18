#[cfg(feature = "types")]
pub fn mismatch() -> u32 {
    "wrong"
}
pub fn moved() {
    let s = String::new();
    drop(s);
    drop(s);
}
