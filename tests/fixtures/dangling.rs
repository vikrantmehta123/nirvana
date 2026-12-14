fn longest<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.len() > b.len() {
        a
    } else {
        b
    }
}
fn main() {
    let a = String::from("Vikrant");
    let result;
    {
        let b = String::from("Varad");
        result = longest(&a, &b);
    }
    println!("{:?}", result);
}
