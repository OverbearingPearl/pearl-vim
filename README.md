# pearl-vim

Normal, Insert and Visual, and the verbs a paragraph is written with, as a
state machine.

Not the whole of Vim: no text objects, no `.`, no registers beyond one, no
macros. What is here is the shape -- a mode decides what a key means, an
operator takes a target, `u` takes back the last line -- because that shape
is what a person's hands remember.

The buffer it edits is `pearl-text`'s; the terminal that shows it belongs to
whoever drives this crate.

## Versions

`0.1.0` is the first release, and the shape is meant to hold. A `0.1.x`
release adds; it does not change what is already here.

`Command` grows when an editor learns a verb, and `Mode` grows when vim
gains one -- Visual-line and Replace are the next two. Both are
`#[non_exhaustive]`, so a host writes one `_` arm once and a new one
arrives without a new release of the host.

A change that cannot be an addition is `0.2.0`, and its notes say the one line
a host edits.

## Building

```
make lint     # the check suite in ci/
make test     # the stories in crates/*/tests/
```

The suite arrives as a subtree in `ci/` and is shared with the other crates of
this family; `config/ci.toml` is this repository's own.
