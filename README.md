# pearl-vim

Vim's modal text-editing keys as a state machine, over `pearl-text`'s buffer.

Modes decide what a key means; operators take targets; counts repeat them and
`.` repeats the last change. Terminals, screens and event loops belong to the
host, not to this crate.

```sh
make lint     # the check suite in ci/
make test     # the stories in crates/*/tests/
```

`ci/` is a subtree of `ci-rust`, shared with the rest of the family.
`config/ci.toml` is this repository's own policy.

## Details

| Document | What it holds |
|----------|---------------|
| [docs/keys.md](docs/keys.md) | Modes, motions, marks, registers, searches, substitution, case, numbers |
| [docs/versions.md](docs/versions.md) | What a `0.1.x` release promises |

## In the family

- **Built on:** [pearl-text](https://github.com/OverbearingPearl/pearl-text) —
  the buffer and key vocabulary live there.
- **Used by:** [pearl-input](https://github.com/OverbearingPearl/pearl-tui),
  [pearl-ui](https://github.com/OverbearingPearl/pearl-agent),
  [pearl-keys-playground](https://github.com/OverbearingPearl/pearl-keys-playground)
  and the editor surface in [pearl-agent](https://github.com/OverbearingPearl/pearl-agent).

See [the family map](https://github.com/OverbearingPearl/pearl-agent#the-family)
for the whole set.
