# pearl-vim

Normal, Insert and Visual, and the verbs a paragraph is written with, as a
state machine.

Not the whole of Vim: no text objects, no `.`, no registers beyond one, no
macros. What is here is the shape -- a mode decides what a key means, an
operator takes a target, `u` takes back the last line -- because that shape
is what a person's hands remember.

The buffer it edits is `pearl-text`'s; the terminal that shows it belongs to
whoever drives this crate.

## Building

```
make lint     # the check suite in ci/
make test     # the stories in crates/*/tests/
```

The suite arrives as a subtree in `ci/` and is shared with the other crates of
this family; `config/ci.toml` is this repository's own.
