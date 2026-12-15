# Nirvana

This is a toy project to visualize and explore the source code representations of a single-file
Rust program: AST, Expanded AST, HIR, THIR, and MIR.

We want to use Ratatui for the visualizations.

The goal is to incrementally build the visualizations for the source code representations.
Focus is not on exhaustiveness nor complexity of the Rust language. In fact, we can assume that
all our input programs will be synchronous and mostly simple. The goal is to get a feel for the
Rust language, and in particular the Non-Lexical Lifetimes.

## Important Instructions

- Do NOT write any code, except when user explicitly requests.
- DO NOT prompt the user for what to explore next. Let the user decide what he wants to do next.
- Do NOT dump a lot of information on the user at once. Small sections in a logical order is ideal.
- User is a beginner in Ratatui.
- User will first prefer to read the relevant documentation rather than receiving an answer in the chat. Do
  NOT provide user with an answer in the first ask. Provide links to relevant documentation and point him
  to the relevant sections in the documents. Let the user come back with doubts or clarifications after
  reading the document.
