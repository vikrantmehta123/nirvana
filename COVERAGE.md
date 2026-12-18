# Compiler coverage

**Exhaustiveness has not been established.** The checked inventory contains 440 declarations, 1,363 enum variants and 2,021 field positions. [LAYOUTS.md](LAYOUTS.md) lists the compiler paths, variants and ordered fields, including tuple positions and unit variants. Counts describe declaration checks. They do not imply that every variant was instantiated.

| Definitions | Types | Variants | Fields |
|---|---:|---:|---:|
| rustc_ast, including tokens and formatting | 137 | 414 | 599 |
| rustc_hir, including resolution | 119 | 329 | 560 |
| rustc_middle THIR | 21 | 80 | 194 |
| rustc_middle MIR | 55 | 191 | 255 |
| rustc_public MIR and types | 61 | 230 | 259 |
| rustc_span | 8 | 23 | 24 |
| rustc_type_ir | 19 | 62 | 93 |
| rustc_middle ty | 18 | 26 | 34 |
| rustc_middle middle | 2 | 8 | 3 |

## Reproduction

Run `cargo test --locked` with the pinned compiler and rustc-dev. The compiler integration test invokes the executable on the demo library with its extra feature enabled. It reads all nine structural files, validates child-parent relationships and reference bounds, rejects explicit unsupported fields and missing dispatch tables, and checks semantic examples. It also runs the binary target and verifies early snapshots and error codes on the two failing configurations.

For each compiler-reflected type reached, the schema records all variants and fields, even if a particular value selected just one variant. The test parses the corresponding rustc source files with syn, compares ordered names and tuple arities for matching top-level declarations, requires key AST, HIR, THIR, MIR and public MIR declarations, then compares the resulting report against the checked-in inventory. The exact list of source files lives in `tests/compiler.rs`. The comparison ignores generic instantiations and field type signatures. Macro-generated declarations such as the Thir table container and definitions outside those files can appear in dump schemas without a matching source entry.

When deliberately changing the compiler or fixtures, review the compiler APIs and then run `RUSTVIZ_UPDATE_COVERAGE=1 cargo test --test compiler compiler_pipeline`. Inspect the report diff and update the counts above. A source mismatch fails before the report is written.

## Traversal boundaries

* **Generated inspection** uses the pinned compiler's field metadata for ordinary structs, tuple structs, tuples and active enum payloads, including Option and Result. The inventory covers both AST stages, both HIR modes, shared THIR tree and flat data, the MIR phases and public MIR. The same BasicBlockData objects back CFG inspection. Each dump's schema includes additional encountered instantiations.
* **Handwritten storage readers** cover primitive values, string data, Symbol, spans, Box, references, Arc, slices, arrays, Vec, ThinVec, SmallVec, IndexVec, IndexSlice, HashMap, IndexMap, rustc lists, packed Pu128 and ScalarInt values, constrained u32 IDs, tagged references and CTFE provenance. Collections expose elements and lengths. Allocation capacity, refcounts, hash buckets, table seeds, compiler arenas and list headers are storage details.
* **Handwritten semantic readers** expose HirId, THIR indices, MIR locals, blocks and source scopes, BasicBlocks, interned Ty, Const, Region, GenericArg, Term, Predicate and Clause kinds, and public type and span conversions. Public spans use the bridge to recover internal positions and hygiene. Shared references use links. Specialized readers expose logical content and can differ from private storage layout.
* **Handwritten extraction** selects the file roots, HIR owners and type-checking annotations, available query results, MIR bodies, public items and graph edges. Typed annotations include expression types, generic arguments, adjustments and type-dependent resolutions, plus pattern types, adjustments and binding modes. The inspector does not export the entire TypeckResults object, all owner bookkeeping, empty per-node attribute entries, trait-solving history or every query result.
* **Excluded infrastructure** includes TyCtxt, sessions, query engines, allocator state, interner tables, mutable UnsafeCell contents, OnceLock caches, MIR predecessor caches and phantom markers. Recursing through them would expose implementation state unrelated to the selected program or require unsound reads. Stable MIR's own opaque values remain opaque. AllocId is an identity, without a traversal of the interpreter's allocation store.
* **Unverified or unsupported cases** include unhandled pointer wrappers, raw pointers, union storage, unknown packed fields and failed nightly reflection lookups. Unsupported generic reads have an explicit marker in the arena. No proof covers all representations of lazy token storage or all private interned payloads. Links are selective, including HIR identities, THIR body indices and internal MIR indices. External DefIds, arbitrary integers in public MIR, and every interned or cross-stage identity are not universally resolved. Missing spans remain unavailable. Submodule parses cover source-backed external modules discovered after expansion. Inactive cfg modules and arbitrary include fragments are outside this supplemental pass.

The demo run on x86-64 Linux produced no unsupported-field markers. It included two nested coroutine drop graphs for `fetch`, and all encountered THIR body indices resolved. These observations apply to the fixture and pin.
