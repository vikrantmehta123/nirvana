1. Pin a27f10be2 and check Cargo's actual primary rustc invocation. Replay it with compiler_entrypoint and use -Zunpretty only for text.
2. Snapshot fields to a flat arena. Generate layouts and active payload access from the pinned compiler's own type metadata. Audit field names against rustc-src.
3. Save the parsed crate and resolver_for_lowering before lowering. Implement tree navigation and focused inspection.
4. Extract HIR owners, attach typeck results, and capture Steal query results before MIR consumes THIR and borrow checking consumes built MIR.
5. Extract optimized and public bodies. Pair successor labels with successor indices for graph layout.
6. Add source correspondence, textual views, integration fixtures, navigation and backend tests. Document boundaries and run lint and coverage checks.
