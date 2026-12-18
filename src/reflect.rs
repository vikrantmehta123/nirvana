//! The only layout-sensitive code. Layouts and readers are generated together
//! by the compiler which built the inspected types.
use crate::model::*;
use rustc_index::{Idx, IndexVec};
use rustc_span::{Span, Symbol, source_map::SourceMap};
use std::{any::type_name, collections::HashMap, mem::type_info::*, ptr::DynMetadata};

pub struct Capture<'a> {
    pub a: Arena,
    pub sm: &'a SourceMap,
    pub tcx: Option<ty::TyCtxt<'a>>,
    expansions: HashMap<rustc_span::SyntaxContext, Id>,
    pub seen: HashMap<(&'static str, usize, usize), Id>,
}
impl<'a> Capture<'a> {
    pub fn new(sm: &'a SourceMap) -> Self {
        Self {
            a: Arena::default(),
            sm,
            tcx: None,
            expansions: HashMap::new(),
            seen: HashMap::new(),
        }
    }
    pub fn put<T: Read + ?Sized>(&mut self, p: Option<Id>, field: &str, x: &T) -> Id {
        let name = type_name::<T>();
        let id = self.a.add(p, field, short(name));
        self.a.type_of(id, name);
        // HIR also stores expressions inline in slices. Register their
        // addresses before the secondary owner table visits them again.
        if name == type_name::<rustc_hir::Expr>() || name == type_name::<rustc_hir::Pat>() {
            self.shared(id, x)
        } else {
            x.read(self, id)
        }
        id
    }
    fn shared<T: Read + ?Sized>(&mut self, i: Id, x: &T) {
        let key = (
            type_name::<T>(),
            std::ptr::from_ref(x).addr(),
            size_of_val(x),
        );
        if size_of_val(x) > 0 {
            if let Some(&prev) = self.seen.get(&key) {
                self.a.nodes[i].link = Some(prev);
                return;
            }
            self.seen.insert(key, i);
        }
        self.a.nodes[i].ty = short(key.0).into();
        x.read(self, i)
    }
    fn seq<T>(&mut self, i: Id, s: &[T]) {
        self.a.nodes[i].value = format!("[{}]", s.len());
        for (j, x) in s.iter().enumerate() {
            self.put(Some(i), &j.to_string(), x);
        }
    }
}
fn short(s: &str) -> &str {
    if s.starts_with("pattern_type!(u32") {
        return "u32";
    }
    if s.starts_with('(') {
        return "tuple";
    }
    if s.starts_with('[') {
        return "slice";
    }
    s.split('<').next().unwrap().rsplit("::").next().unwrap()
}
pub trait Read {
    fn read(&self, c: &mut Capture, i: Id);
}
struct Field {
    id: std::any::TypeId,
    name: &'static str,
    ty: &'static str,
    offset: usize,
    meta: Option<DynMetadata<dyn Dispatch>>,
}
struct Variant {
    id: Option<VariantId>,
    name: &'static str,
    fields: &'static [Field],
}
// SAFETY: allocate exactly n properly aligned slots, initialize each once,
// then freeze the allocation before publishing the immutable slice.
macro_rules! table {
    ($t:ty, $n:expr, $i:ident, $e:expr) => {{
        let n = $n;
        if n == 0 {
            &[] as &[$t]
        } else {
            let p = unsafe {
                std::intrinsics::const_allocate(n * size_of::<$t>(), align_of::<$t>()).cast::<$t>()
            };
            let mut $i = 0;
            while $i < n {
                let item = $e;
                unsafe { p.add($i).write(item) };
                $i += 1;
            }
            unsafe {
                let frozen = std::intrinsics::const_make_global(p.cast());
                std::slice::from_raw_parts(frozen.cast::<$t>(), n)
            }
        }
    }};
}

fn read_field(field: &dyn Dispatch, c: &mut Capture, id: Id) {
    stacker::maybe_grow(128 * 1024, 2 * 1024 * 1024, || field.dispatch(c, id));
}

// Some projection types fail the nightly reflection trait solver. Recover
// the identical vtable by a checked TypeId match and a Rust unsizing coercion.
fn known(id: std::any::TypeId) -> Option<DynMetadata<dyn Dispatch>> {
    use ty::TyCtxt;
    macro_rules! check {
        ($($t:ty),*) => {$(
            if id == const { of::<$t>() } {
                let ptr = std::ptr::null::<$t>() as *const dyn Dispatch;
                return Some(std::ptr::metadata(ptr));
            }
        )*};
    }
    check!(
        rustc_type_ir::FnSigTys<TyCtxt<'static>>,
        ty::Region<'static>,
        ty::Const<'static>,
        ty::ScalarInt,
        mir::interpret::AllocId,
        mir::interpret::CtfeProvenance,
        ty::Binder<'static, ty::GenericArgs<'static>>,
        ty::Binder<'static, rustc_type_ir::FnSigTys<TyCtxt<'static>>>,
        rustc_type_ir::UnsafeBinderInner<TyCtxt<'static>>,
        ty::LateParamRegion<'static>,
        std::num::NonZeroU8,
        std::num::NonZeroU32,
        std::num::NonZeroU64
    );
    None
}
impl<T> Read for T {
    default fn read(&self, c: &mut Capture, i: Id) {
        let (get, variants) = const {
            let t = of::<T>();
            let en = matches!(t.info(), TypeKind::Enum);
            let count = match t.info() {
                TypeKind::Enum => t.variants(),
                TypeKind::Tuple | TypeKind::Struct => 1,
                _ => 0,
            };
            let get = if en { Some(t.variant_getter()) } else { None };
            let variants = table!(Variant, count, v, {
                let fields = table!(Field, t.fields(v), j, {
                    let f = t.field(v, j);
                    Field {
                        id: f.type_id(),
                        name: f.name(),
                        ty: f.type_id().name(),
                        offset: f.offset(),
                        meta: match f.type_id().trait_info_of::<dyn Dispatch>() {
                            Some(x) => Some(x.get_vtable()),
                            None => None,
                        },
                    }
                });
                Variant {
                    id: if en { Some(t.variant(v)) } else { None },
                    name: if en { t.variant(v).name() } else { "" },
                    fields,
                }
            });
            (get, variants)
        };
        if variants.is_empty()
            && type_name::<T>().starts_with("pattern_type!(u32 is ")
            && size_of::<T>() == 4
        {
            // SAFETY: this pinned primitive pattern type is a constrained u32.
            let n = unsafe { std::ptr::from_ref(self).cast::<u32>().read_unaligned() };
            c.a.nodes[i].value = n.to_string();
            return;
        }
        if variants.is_empty() {
            c.a.nodes[i].value = format!("unsupported {}", type_name::<T>());
            return;
        }
        if !c.a.schema.contains_key(type_name::<T>()) {
            c.a.schema.insert(
                type_name::<T>().into(),
                variants
                    .iter()
                    .map(|v| {
                        format!(
                            "{}({})",
                            v.name,
                            v.fields
                                .iter()
                                .map(|f| format!(
                                    "{}: {}{}",
                                    f.name,
                                    f.ty,
                                    if f.meta.is_none() && known(f.id).is_none() {
                                        "!"
                                    } else {
                                        ""
                                    }
                                ))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })
                    .collect(),
            );
        }
        let base = std::ptr::from_ref(self).cast::<()>();
        // SAFETY: getter is specialized for exactly T, self is live and aligned.
        let active = get.map(|g| unsafe { g(base) });
        let v = variants.iter().find(|v| v.id == active).unwrap();
        c.a.nodes[i].value = v.name.into();
        for f in v.fields {
            // SAFETY: only the active payload is projected. The vtable comes from
            // this same field's TypeId. Never store a reference outside this call.
            let Some(meta) = f.meta.or_else(|| known(f.id)) else {
                let j = c.a.add(Some(i), f.name, f.ty);
                c.a.nodes[j].value = "unsupported dispatch".into();
                continue;
            };
            if !base
                .wrapping_byte_add(f.offset)
                .addr()
                .is_multiple_of(meta.align_of())
            {
                let j = c.a.add(Some(i), f.name, f.ty);
                c.a.nodes[j].value = "unsupported packed field".into();
                continue;
            }
            let x = unsafe {
                &*std::ptr::from_raw_parts::<dyn Dispatch>(base.byte_add(f.offset), meta)
            };
            let id = c.a.add(Some(i), f.name, short(x.typename()));
            c.a.type_of(id, x.typename());
            read_field(x, c, id);
        }
    }
}
macro_rules! scalar {
    ($($t:ty),*) => {$(
        impl Read for $t {
            fn read(&self, c: &mut Capture, i: Id) {
                c.a.nodes[i].value = format!("{self:?}");
            }
        }
    )*};
}
scalar!(
    u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize, bool, char, f32, f64, String
);
impl Read for str {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = self.into()
    }
}
impl Read for Symbol {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = self.as_str().into();
        c.put(Some(i), "index", &self.as_u32());
    }
}
impl<T: Read + ?Sized> Read for &T {
    fn read(&self, c: &mut Capture, i: Id) {
        c.shared(i, *self)
    }
}
impl<T: Read + ?Sized> Read for Box<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.put(Some(i), "pointee", &**self);
    }
}
impl<T: Read + ?Sized> Read for std::sync::Arc<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.shared(i, &**self)
    }
}
impl<T> Read for [T] {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self)
    }
}
impl<T, const N: usize> Read for [T; N] {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self)
    }
}
impl<T> Read for Vec<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self)
    }
}
impl<T> Read for thin_vec::ThinVec<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self)
    }
}
impl<A: smallvec::Array> Read for smallvec::SmallVec<A> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self)
    }
}
impl<I: Idx + std::fmt::Debug, T> Read for IndexVec<I, T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = format!("[{}]", self.len());
        for (j, x) in self.iter_enumerated() {
            c.put(Some(i), &format!("{j:?}"), x);
        }
    }
}
impl<K, V, S> Read for indexmap::IndexMap<K, V, S> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = format!("[{}]", self.len());
        for (j, (k, v)) in self.iter().enumerate() {
            let e = c.a.add(Some(i), &j.to_string(), "entry");
            c.put(Some(e), "key", k);
            c.put(Some(e), "value", v);
        }
    }
}
impl Read for Span {
    fn read(&self, c: &mut Capture, i: Id) {
        let d = self.data_untracked();
        let p = Some(i);
        c.put(p, "lo", &d.lo);
        c.put(p, "hi", &d.hi);
        c.put(p, "ctxt", &d.ctxt);
        c.put(p, "parent", &d.parent);
        if !d.ctxt.is_root() {
            let j = c.a.add(p, "expansion", "ExpnData");
            if let Some(&other) = c.expansions.get(&d.ctxt) {
                c.a.nodes[j].link = Some(other)
            } else {
                c.expansions.insert(d.ctxt, j);
                d.ctxt.outer_expn_data().read(c, j);
            }
        }
        if self.is_dummy() {
            c.a.nodes[i].value = "dummy".into();
            return;
        }
        let s = self.source_callsite();
        let a = c.sm.lookup_char_pos(s.lo());
        let b = c.sm.lookup_char_pos(s.hi());
        let file = a.file.name.prefer_local_unconditionally().to_string();
        c.a.nodes[i].value = format!(
            "{}:{}:{}–{}:{} {:?}",
            file,
            a.line,
            a.col.0 + 1,
            b.line,
            b.col.0 + 1,
            d.ctxt
        );
        c.a.nodes[i].loc = Some(Box::new(Location {
            file,
            line: a.line,
            col: a.col.0,
            end: b.line,
            last: b.col.0,
            generated: self.from_expansion(),
        }));
    }
}
use rustc_middle::ty;
impl<T> Read for &ty::List<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self.as_slice())
    }
}
impl<T> Read for &ty::ListWithCachedTypeInfo<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, self.as_slice())
    }
}
impl<I: Idx, T> Read for rustc_index::IndexSlice<I, T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.seq(i, &self.raw)
    }
}
impl Read for ty::Ty<'_> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = format!("{self}");
        c.put(Some(i), "kind", &self.kind_ref());
    }
}
macro_rules! kinds {
    ($($t:ty),*) => {$(
        impl Read for $t {
            fn read(&self, c: &mut Capture, i: Id) {
                c.put(Some(i), "kind", &self.kind());
            }
        }
    )*};
}
kinds!(
    ty::Const<'_>,
    ty::Region<'_>,
    ty::GenericArg<'_>,
    ty::Predicate<'_>,
    ty::Clause<'_>,
    ty::Term<'_>
);
impl<T> Read for std::cell::UnsafeCell<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = "excluded mutable storage".into()
    }
}
impl<T> Read for std::sync::OnceLock<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = "excluded cache".into()
    }
}
impl<T> Read for std::marker::PhantomData<T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = "marker".into()
    }
}
impl<K, V, S> Read for HashMap<K, V, S> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = format!("[{}]", self.len());
        for (j, (k, v)) in self.iter().enumerate() {
            let e = c.a.add(Some(i), &j.to_string(), "entry");
            c.put(Some(e), "key", k);
            c.put(Some(e), "value", v);
        }
    }
}
trait Dispatch {
    fn typename(&self) -> &'static str;
    fn dispatch(&self, c: &mut Capture, i: Id);
}
impl<T> Dispatch for T {
    fn typename(&self) -> &'static str {
        type_name::<T>()
    }
    fn dispatch(&self, c: &mut Capture, i: Id) {
        self.read(c, i)
    }
}
macro_rules! ids {
    ($($t:ty),*) => {$(
        impl Read for $t {
            fn read(&self, c: &mut Capture, i: Id) {
                c.a.nodes[i].value = format!("{self:?}");
                c.put(Some(i), "index", &self.index());
            }
        }
    )*};
}
use rustc_middle::{mir, thir};
ids!(
    thir::ArmId,
    thir::BlockId,
    thir::ExprId,
    thir::StmtId,
    thir::ParamId,
    mir::Local,
    mir::BasicBlock,
    mir::SourceScope
);
impl Read for mir::BasicBlocks<'_> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = format!("[{}]", self.len());
        for (bb, data) in self.iter_enumerated() {
            c.put(Some(i), &format!("{bb:?}"), data);
        }
    }
}
impl Read for rustc_public::ty::Ty {
    fn read(&self, c: &mut Capture, i: Id) {
        c.a.nodes[i].value = format!("{self:?}");
        c.put(Some(i), "kind", &self.kind());
    }
}
impl Read for ty::ScalarInt {
    fn read(&self, c: &mut Capture, i: Id) {
        c.put(Some(i), "data", &self.to_bits_unchecked());
        c.put(Some(i), "size", &self.size().bytes());
    }
}
use rustc_data_structures::{
    aligned::Aligned,
    tagged_ptr::{Tag, TaggedRef},
};
impl<P: Aligned, T: Tag> Read for TaggedRef<'_, P, T> {
    fn read(&self, c: &mut Capture, i: Id) {
        c.put(Some(i), "tag", &self.tag());
        c.put(Some(i), "pointer", &self.pointer());
    }
}
scalar!(
    std::num::NonZeroU8,
    std::num::NonZeroU32,
    std::num::NonZeroU64
);
impl Read for rustc_data_structures::packed::Pu128 {
    fn read(&self, c: &mut Capture, i: Id) {
        let v = self.0;
        c.put(Some(i), "0", &v);
    }
}
impl Read for rustc_public::ty::Span {
    fn read(&self, c: &mut Capture, i: Id) {
        let t = c.tcx.expect("public spans are captured in the bridge");
        let span: Span = rustc_public::rustc_internal::internal(t, *self);
        span.read(c, i)
    }
}
impl Read for rustc_hir::HirId {
    fn read(&self, c: &mut Capture, i: Id) {
        let Self { owner, local_id } = self;
        c.a.nodes[i].value = format!("{}:{}", owner.def_id.index(), local_id.index());
        c.put(Some(i), "owner", owner);
        c.put(Some(i), "local_id", local_id);
    }
}
impl Read for mir::interpret::CtfeProvenance {
    fn read(&self, c: &mut Capture, i: Id) {
        let (id, immutable, shared_ref) = self.into_parts();
        c.put(Some(i), "alloc_id", &id);
        c.put(Some(i), "immutable", &immutable);
        c.put(Some(i), "shared_ref", &shared_ref);
    }
}
