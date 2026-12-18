use proc_macro::TokenStream;
#[proc_macro]
pub fn answer(_: TokenStream) -> TokenStream {
    "pub const ANSWER: usize = 42;".parse().unwrap()
}
