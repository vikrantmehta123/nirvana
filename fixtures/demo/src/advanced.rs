#[derive(Clone, Debug)]
pub struct Vector<T, const N: usize>(pub [T; N]);
pub const fn square(x: i32) -> i32 {
    x * x
}
pub static NUMBERS: [i32; 4] = [square(3); 4];
pub union Bytes {
    pub x: u32,
    pub y: [u8; 4],
}
unsafe extern "C" {
    pub fn func(x: usize) -> i32;
}
pub async fn collect(x: Vec<usize>) -> Vec<String> {
    let mut v = Vec::new();
    for i in x {
        let s = async move { format!("value {i}") };
        v.push(s.await);
    }
    v
}
pub fn pick<'a, T>(t: &'a [T]) -> Option<&'a T> {
    match t {
        [x, ..] => Some(x),
        [] => None,
    }
}
pub fn run() -> String {
    let s = String::from("test");
    let f = move || s.clone();
    f()
}
pub fn convert(n: u8) -> u8 {
    let v: Option<u8> = Some(n);
    if let Some(1..=5) = v { 2 } else { 0 }
}
