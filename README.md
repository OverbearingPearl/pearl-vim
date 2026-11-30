# pearl-vim

Normal, Insert and Visual, and the verbs a paragraph is written with, as a
state machine.

Not the whole of Vim: no text objects, no `.`, no macros. What is here is
the shape -- a mode decides what a key means, an operator takes a target,
`u` takes back the last line -- because that shape is what a person's hands
remember.

`Register` is an enum rather than a string because a vim register holds more
than words: a macro is one too. For now it holds words and remembers whether
they came from whole lines, which is the difference `p` acts on -- `yy` then
`p` opens a line and a marked run then `p` goes in at the caret. `"` names
the register a verb writes to or pastes from; `"` alone is the unnamed one.

The buffer it edits is `pearl-text`'s; the terminal that shows it belongs to
whoever drives this crate.

## Versions

`0.1.0` is the first release, and the shape is meant to hold. A `0.1.x`
release adds; it does not change what is already here.

`Command` grows when an editor learns a verb, and `Mode` grows when vim
gains one -- Replace is the next. `Register` grows when a register learns
to hold something new, and the macro mode is the next one. Both are `#[non_exhaustive]`, so a host
writes one `_` arm once and a new one arrives without a new release of the
host.

A change that cannot be an addition is `0.2.0`, and its notes say the one line
a host edits.

## Building

```
make lint     # the check suite in ci/
make test     # the stories in crates/*/tests/
```

The suite arrives as a subtree in `ci/` and is shared with the other crates of
this family; `config/ci.toml` is this repository's own.
