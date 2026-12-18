# rustviz

Explore a Rust package from its parsed syntax to the control flow of a coroutine. Select an expression, press `i` to focus its fields, then use `s` to see the source range. The tree, field inspector and graph use snapshots of live compiler objects.

## Build and run

Tested on x86-64 Linux. Install rustup, a C toolchain and a linker. In this directory run

```sh
rustup toolchain install nightly-2026-12-14 --profile minimal --component rustc-dev,rust-src,rustfmt,clippy
cargo build --locked
./target/debug/rustviz fixtures/demo --lib -F extra
```

The build checks the compiler revision. Keep the toolchain installed at the same location because the executable loads its compiler libraries and runs its Cargo and rustc. If the exact revision is already installed as `nightly`, `cargo +nightly build --locked` works too. To install the command in Cargo's bin directory, use `cargo install --path . --locked`.

```sh
rustviz .
rustviz /path/to/my-crate --bin server --release
rustviz fixtures/demo --no-default-features --features extra
rustviz fixtures/broken
rustviz fixtures/demo --dump /tmp/rustviz-session
```

Pass a single Cargo package root. By default the library wins, followed by the first binary in Cargo metadata. Use `--lib` or `--bin NAME` to select explicitly. Cargo also accepts `--all-features` and `--target TRIPLE` through the CLI. Install the target standard library for the pinned toolchain first. Build scripts and procedural macros run as in Cargo, potentially multiple times. Use trusted packages. Cargo may update its lockfile, dependency cache and target directory. rustviz does not edit source files or manifests.

`--dump` requires an empty or new directory. Extensionless files contain JSON arenas. Each `.txt` holds native compiler output or the diagnostics for that mode. Compilation failure produces a nonzero exit in dump mode and keeps earlier results. The interactive session stays open for inspection. Use `!` for diagnostics.

The eight tabs are Source, Expanded, AST, HIR, Typed, THIR, MIR and CFG. HIR opens as text. Press `v` for its tree. All 15 compiler modes remain available through `--dump`.

## Follow an async function

1. Open `fixtures/demo --lib`. In AST, search for `fetch`, use `h` to move up to the function, and press `i`. Look at its signature, body, attributes and spans. Switch to Expanded to see the generated code. Search for `ANSWER` to find the constant emitted by the local procedural macro.
2. In Typed, search for `typeck` and inspect the enclosing expression. Expand `node_type`, `adjustments` and `args`. Links marked ↗ lead to shared nodes. Press Backspace to return.
3. Search for `fetch` in THIR. Open the body and its root expression. Press `i` on a body to inspect its index tables. Enter on an ExprId follows it.
4. In MIR press `p` to reach built MIR and search for `Yield`. In optimized MIR look for `coroutine_layout` and the generated drop bodies. In CFG use `/fetch` then `n` to cycle through related bodies. Follow branches with `l`, inspect a block with `i`, or jump to structured MIR with Enter.

## Keyboard

| Keys | Action |
|---|---|
| Tab, Shift+Tab | Next or previous tab, retaining independent state |
| j, k or ↓, ↑ | Down or up |
| h, l or ←, → | Fold or parent, open or first child |
| Enter, Space | Enter follows a link or toggles a branch. Space always toggles |
| e, c | Expand or collapse this subtree |
| E, C | Expand or collapse the whole tree or focused subtree |
| [, ] | Previous or next sibling |
| i | Focus the selected value or close the inspector. Enter inside focuses a nested field |
| Esc | Up one inspection level, close an overlay or cancel search |
| Backspace | Return from a jump |
| v | Toggle native text on structural tabs |
| p | Cycle available MIR and CFG phases. Native text always uses rustc's standard phase |
| s | Source overlay for a structural selection, highlighted when available |
| m | Jump to the next structural view with a nearby span in the same file. Always approximate |
| /, Enter | Search fields, kinds and values, text lines or CFG body names |
| n, N | Next or previous match |
| g, G | Beginning or end |
| Ctrl+d, Ctrl+u, PageDown, PageUp | Half page down or up |
| H, L | Scroll horizontally |
| !, ? | Diagnostics or help |
| r | Reload after extraction completes |
| q, Ctrl+c | Quit |

In CFG, arrows pan, j and k select blocks, and [ and ] change bodies. Use a and d to choose an edge index. l follows the indexed successor and h follows the indexed predecessor, wrapping the index to the available choices. Backspace returns within the body. Enter jumps between a CFG block and its MIR BasicBlockData. Space expands that node in MIR.

## Verification and limits

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

See [architecture](ARCHITECTURE.md), [coverage boundaries](COVERAGE.md) and the [field inventory](LAYOUTS.md). The implementation uses experimental compiler and reflection APIs. Full coverage of every reachable rustc type is unverified. Workspaces, arbitrary non-UTF-8 command lines and custom compiler wrappers are outside the tested configuration. Large expansions can require substantial memory, disk and time. Snapshots and native text are eagerly cached. Reload resets navigation. Stable MIR depends on the nightly bridge and its supported constructs. Source ranges use the current local files and can go stale after edits. Syntax coloring tokenizes visible lines independently, so multiline tokens can be colored imperfectly.
