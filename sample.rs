fn longest<'a>(str1: &'a str, str2: &'a str) -> &'a str {
    if str1.len() > str2.len() {
        str1
    } else {
        str2
    }
}

pub fn main() {
    let a = String::from("hellooo");
    let result;
    {
        let b = String::from("world");
        result = longest(&a, &b);
        println!("{}", result);
    }
}
