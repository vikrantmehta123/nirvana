pub mod inner {
    pub trait Get {
        type Value;
        fn get(&self) -> Self::Value;
    }
    pub enum Maybe<T> {
        Value(T),
        Empty,
    }
    pub struct Borrow<'a, T>(pub &'a T);
    impl<'a, T> Get for Borrow<'a, T> {
        type Value = &'a T;
        fn get(&self) -> &'a T {
            self.0
        }
    }
    pub fn sum(x: &dyn Get<Value = i32>) -> i32 {
        let v = x.get();
        let p = &raw const v;
        let n = unsafe { *p };
        (0..n).map(|i| i * 2).sum()
    }
}
