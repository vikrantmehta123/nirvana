fn main() {
    let mut word = String::from("Rust");
    let view = &word;
    println!("{view}");
    word.push('!');
}
