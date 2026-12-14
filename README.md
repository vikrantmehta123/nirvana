# Nirvana

**Follow a Rust reference from source code to the borrow checker, one compiler step at a time.**

Nirvana is an interactive terminal explorer for single-file Rust programs. Start with a ten-step lifetime tour or open your own file. Fold syntax trees, take a branch through a control-flow graph, and see exactly which MIR points rustc includes in a region.

```text
  ◢ NIRVANA  /  Control-flow graph                                                               ✓  Compiled
  LIFETIMES  06/10  Take a branch                                                        ‹ p Prev   n Next ›
 1 AST  2 Expanded  3 HIR  4 THIR  5 MIR  6 CFG  7 Loans  8 Regions  9 Report
╭ ◈  choose.rs ──────────────────────────────╮╭ CFG  /  choose    1/4 ───────────────────────────────────────╮
│   1  fn choose<'a>(                        ││                        History   bb0                         │
│   2      first: &'a str,                   ││          ┏ ● bb0 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓          │
│   3      second: &'a str,                  ││          ┃           L6  if prefer_first          ┃          │
│   4      prefer_first: bool,               ││          ┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛          │
│   5  ) -> &'a str {                        ││               ╭──────────────┴──────────────╮                │
│   6 ▎    if prefer_first {                 ││            ▼ false                        ▼ true             │
│   7          first                         ││ ╭ ▶ bb2 ────────────────────╮  ╭ bb1 ──────────────────────╮ │
│   8      } else {                          ││ │        L9  second         │  │         L7  first         │ │
│   9          second                        ││ ╰───────────────────────────╯  ╰───────────────────────────╯ │
│  10      }                                 ││               ╰──────────────┬──────────────╯                │
│  11  }                                     ││                              ▼                               │
│  12                                        ││          ╭ bb3 ───────────────────────────────────╮          │
│  13  fn main() {                           ││          │                 return                 │          │
│  14      let a = String::from("hello");    ││          ╰────────────────────────────────────────╯          │
│  15      let b = String::from("rust");     ││               Enter  →  bb2   ·   false   1/2                │
╰────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────────╯
  ↑↓ Edge   Enter Follow   Backspace Back   ←→ Block   g List
  i Inspect  Tab Stage  e Edit  t Tour  f Focus  ? Help  q Quit
```

## Get started

Install [Rust with rustup](https://rustup.rs/). From this checkout, install the minimal nightly compiler and build the CLI with stable Rust.

```sh
rustup toolchain install nightly --profile minimal
cargo +stable install --path . --locked
nirvana
```

To try it without installing the binary, run `cargo run --locked`. Use a UTF-8 terminal at least 66 columns wide and 20 rows tall. A 120 × 32 window gives the graphs room to breathe.

## Your first five minutes

1. **Find the promise.** Start `nirvana` and look at [choose.rs](examples/choose.rs). The two inputs and the result share `'a`. The caller must be prepared for the result to borrow from either input. The annotation cannot extend the life of either string.
2. **Follow the transformation.** Press **n** to advance and **p** to go back. Compare the `println!` macro with its expansion. In THIR, use **/** to search for `Borrow` and **.** to jump to the next match.
3. **Take a branch.** At the CFG step, select `false` with ↑ or ↓ and press **Enter**. The false branch copies the second reference into `_0`, the return place. Press **Backspace** and follow the other branch. Both branches reach the same return block.
4. **Read a constraint.** In Regions, `A ⊇ B` means A must include all the points required by B. Follow a `Return` constraint with **Enter** to see how the output relates to an input.
5. **Move the last use.** In [last_use.rs](examples/last_use.rs), the shared reference is last used before the string is mutated. Press **e**, add another `println!("{view}");` immediately before `word.push('!');`, then press **F5** and **7**. Look for the extra points covered by the borrow.

## Explore your own Rust

```sh
nirvana --explore path/to/file.rs
```

You can also press **e**, clear the draft with **Ctrl+A**, paste a complete file, and press **F5**. The editor works on a temporary copy. **Esc** cancels an edit, **0** restores the initial source, and **d** reopens the latest analyzed draft. Drafts disappear when you quit.

Nirvana analyzes the file as a Rust 2024 library, so snippets can contain functions without a `main`. Use self-contained code with the standard library. Cargo dependencies, build scripts, and sibling module files are outside this workflow. Use trusted source files. Nirvana invokes your local compiler in a temporary directory and never runs the resulting program. The compiler can still read files and environment variables through macros.

## Navigate control flow

Press **6** for the control-flow graph. **●** marks the current basic block and **▶** marks the destination of the selected edge. Choose an edge with **↑ ↓**, follow it with **Enter**, and press **Backspace** to restore both the previous block and your branch choice. The history shows recent visits, including manual jumps.

For larger functions, press **g** to browse a list of blocks, outgoing edges, and source previews. Search for a block such as `bb12` with **/** and press **Enter** to return to the graph. **i** shows every instruction in the current block. The graph shows the current neighborhood and keeps simple four-block branches and their join together.

## Inspect a node

Press **1**, select **Function choose**, and press **i**. The inspector opens the compiler’s `Item` struct for that exact occurrence. Select `kind: Fn(` and press **Enter** to look inside the function. Look for its identifier, generics, signature, and body. Each view exposes the fields rustc actually emitted at that stage.

- **Enter** expands or folds the selected field. **a** opens or closes all nested fields.
- **Backspace** selects the parent, then returns to the selected loan from its region view. **← →** pan across long compiler values.
- **i** or **Esc** closes the inspector and returns to the same selection.

Tree labels spell out terms such as **Pattern**, **Expression**, and **Type**. The inspector preserves rustc’s original spelling, including `Pat`, `Expr`, and `Ty`. The selected value appears in a separate panel. In MIR, **i** shows the full instruction, available local declarations, and inferred regions containing that point. In the graph, it lists the selected block’s instructions.

## Keyboard reference

| Key | Action |
| --- | --- |
| **1** – **4** | Parsed AST, expanded AST, HIR, and typed HIR (THIR) |
| **5** – **9** | MIR, control flow, loans, regions, and compiler report |
| **Tab** / **Shift+Tab** | Next or previous view |
| **↑ ↓** / **j k** | Select a row or outgoing edge |
| **← →** / **h l** | Pan long rows, or switch blocks in the graph |
| **i** | Inspect fields, an instruction, or a basic block |
| **Enter** | Fold a tree, open a MIR block, follow an edge, or inspect a region |
| **g** | Switch between the graph and its block list |
| **Backspace** | Retrace graph or region navigation |
| **b** / **B** | Next or previous function, closure, or other MIR body |
| **[** / **]** | Cycle through loan regions, then other inferred regions |
| **r** | Toggle indexed MIR and the raw NLL dump in view 5 |
| **/** / **.** | Search visible rows and repeat the search |
| **J K** / **f** | Scroll source or focus the compiler pane |
| **t** / **n** / **p** | Start the tour, advance, or go back |
| **?** / **q** | Help or quit |

## Reading the compiler data

A location such as `bb2[6]` is instruction 6 of basic block 2, counting from zero. Each block ends with a terminator. Follow the graph to determine possible execution paths. Block numbers alone do not give execution order.

In **Loans**, **◆** marks where a loan is issued. **●** marks other points in its inferred region. **!** marks a potential invalidation inside the region when rustc supplies the corresponding fact. Only rustc's report establishes whether the code was rejected. The strip above the instructions groups MIR points by block. Solid segments show region membership, and the highlighted cell follows your selection. A region can cover disconnected ranges of MIR points. This is why the closing brace of a scope is a poor guide to the last use of a borrow.

The explorer uses rustc’s syntax and typed tree printers, the non-lexical lifetime (NLL) MIR snapshot, and loan invalidation facts. Source highlights follow available local MIR spans. Compiler-generated operations may have no local span. The tree hides compiler bookkeeping until you inspect a node. Press **r** in MIR to inspect the original snapshot.

## Text and graph exports

A bare path retains the original text CLI. These commands work without a terminal.

```sh
nirvana examples/choose.rs
nirvana --stage hir --dot examples/choose.rs > hir.dot
nirvana --stage thir --svg examples/choose.rs > thir.svg
nirvana --stage mir examples/choose.rs
nirvana --stage mir --dot examples/choose.rs > control-flow.dot
nirvana --stage mir --svg examples/choose.rs > control-flow.svg
nirvana --stage regions examples/last_use.rs
printf 'fn main() {}\n' | nirvana --stage ast -
```

The MIR export uses rustc’s printable MIR and its corresponding control-flow graph. It can have fewer temporaries and different block numbers than the earlier borrow-checking snapshot in the explorer. Only the MIR SVG command needs Graphviz’s `dot` executable.

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -- --include-ignored
```

The last command includes live compiler tests for the tour, library inputs, and diagnostics. Nightly dump formats are unstable. When reporting a parser problem, include the output of `rustc +nightly -Vv`, the affected stage, and a small reproducer. If rustc rejects an edit, press **9** to read the diagnostics. Some later views may be unavailable.
