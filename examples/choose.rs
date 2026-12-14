fn choose<'a>(
    first: &'a str,
    second: &'a str,
    prefer_first: bool,
) -> &'a str {
    if prefer_first {
        first
    } else {
        second
    }
}

fn main() {
    let a = String::from("hello");
    let b = String::from("rust");
    let picked = choose(&a, &b, true);
    println!("{picked}");
}
