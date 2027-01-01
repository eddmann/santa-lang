# Formatting Sleigh

Use this convention for hand-written Sleigh, including library changes and
examples. It is a style guide. The translators preserve semantics and may
discard comments and reflow code. Tinsel currently formats Santa syntax only.

* Write UTF-8 with LF line endings, two spaces per indentation level, no
  trailing spaces and one final newline. Aim for 80 columns. Keep literals
  and long atomic names intact.
* Separate tokens with one space. Keep delimiters tight against contents.
  Never separate arguments with commas. Attach quote, backtick, `,` and
  `,@` to the following form. Keep the macro name and parameter vector
  together when they fit. Indent the template one level below the head.
  Keep prefixes adjacent in `..xs`,
  `@slow`, `#{...}`, `#[...]` and labels such as `part_one:`.
* Put `import_macros` declarations first, one per line. Leave a blank line
  after the group. Format runtime `import` as an ordinary expression.
* Leave a blank line between top-level definitions and between Runner
  sections. Group related short local bindings without blank lines.
* Keep a short form on one line. When it breaks, keep the head and its
  identifying argument together. This includes a let target, a parameter
  vector, a condition, a match subject or a pipeline seed. Indent the
  remaining children one level and put each on its own line.
* Align peer stages, sibling arms and branch expressions. Keep a guard
  beside its pattern when it fits. Break a long collection between elements,
  retaining each dictionary key and value as a pair.
* Close all completed forms on the final content line. Do not align bodies
  under the last character of an arbitrarily long name.
* Place a semicolon and one space before a comment. Prefer a comment on its
  own line above the decision it explains. Keep all semicolons and escapes
  inside strings unchanged.

```lisp
(let points
  (fn [position]
    (match position
      ([x y] :when (== x y) (* 2 x))
      ([x y] (+ x y))
      (_ 0))))

(part_one:
  (|> input
    lines
    (map (>> ints points))
    sum))

(test:
  (input: "2 3\n4 4")
  (part_one: 13))
```

A rest binder `..xs` and a range head `(.. xs)` have distinct token
boundaries. Never introduce or remove a boundary that changes a form.
An automatic rewriter must also preserve the distinction between a call
and an operator, every explicit scope, numeric types and the order of
effects. Use the structural tests in [conformance](conformance/) when
changing either printer.
