pub mod nested;
demo_macros::answer!();
macro_rules! double {
    ($x:expr) => {
        $x * 2
    };
}
pub fn add(a: i32, b: i32) -> i32 {
    let result = a + b;
    result
}
pub async fn fetch(input: &str) -> Result<i32, std::num::ParseIntError> {
    let value = std::future::ready(input.parse::<i32>()).await?;
    Ok(double!(value))
}
#[cfg(feature = "extra")]
pub fn enabled() -> bool {
    true
}
pub fn steps(mut n: u32) -> u32 {
    let mut total = 0;
    while n > 0 {
        match n % 3 {
            0 => total += 1,
            1 => total += 2,
            _ => total += n,
        }
        n -= 1;
    }
    total
}
pub mod advanced;
