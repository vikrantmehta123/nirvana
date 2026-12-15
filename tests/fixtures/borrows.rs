struct View<'a, T> {
    data: &'a [T],
}

fn first<'a, 'b>(view: View<'a, u8>, check: fn(&u8) -> bool) -> Option<&'b u8>
where
    'a: 'b,
{
    let View { data } = view;
    let accepts = move |item: &u8| check(item);
    'scan: for item in data {
        if accepts(item) {
            return Some(item);
        }
        continue 'scan;
    }
    None
}

fn main() {
    let mut bytes: [u8; 3] = [0; 3];
    let (head, _) = bytes.split_at_mut(1);
    head[0] += 1;
    let _ = first(View { data: &bytes }, |x| *x > 0);
}
