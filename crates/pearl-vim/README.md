# pearl-vim

Normal, Insert and Visual, and the verbs a paragraph is written with, as a
state machine.

Not the whole of Vim: the text objects are `iw`/`aw`, `iW`/`aW`, `ip`/`ap` and the common
pairs (`i"`/`a"`, `i(`/`a(`, and the same for `'`, `[` and `{`); tags are not
here. `%` hops to the other half of a pair, `*`/`#` search the word under the
caret, and `>>`/`<<` indent or outdent whole lines by four spaces. `:s/old/new`
replaces every match on the current line, `:%s/old/new` in the whole draft.
What is here is the shape -- a mode decides what a key means, an operator
takes a target, a count repeats it, `.` does the last change again -- because
that shape is what a person's hands remember.

`q{register}` records keys and `@{register}` plays them; a replay stops where
a command is meant for the host, because a macro that submits a task is a
task nobody asked for.

`p` puts words after the caret and `P` before it. Whole lines go below or
above the current line. Over a visual mark both replace the selection: `p`
keeps the displaced text in the unnamed register, `P` keeps the source.
A count puts several copies in one undo step. Repeated text is limited to
64 MiB; a single copy has no such limit.

`"a` names a register, `"A` appends to it and `"_` discards the cut. Named
writes leave the unnamed register alone. `"0` keeps the latest unnamed yank
across cuts. Pasting a macro plays its keys.

In Insert, `C-w` erases the word before the caret and `C-u` everything back
to the line's start; `C-r{register}` puts a register's words at the caret,
`C-t` and `C-d` add or remove one indent unit on the line, and `C-o` runs a
single Normal command before writing resumes. An Insert or Replace session is
one undo step, and each Normal command is one too. `Esc` leaves a Visual mark
without ending the session; while a count or a sequence is half typed it
cancels only that much and leaves the host's Cancel for a bare Normal escape.

In Insert, `C-c`, `C-x` and `C-v` copy a selection, cut it and paste. The
shifted chords also work in Normal and Visual, leaving Normal `C-v` and
`C-x` for block selection and decrement. The host supplies clipboard text
through `feed_words` and reads the unnamed register for copy and cut.

The buffer it edits is `pearl-text`'s; the terminal that shows it belongs to
whoever drives this crate. The editor names what the caret means:
`cursor_shape()` gives a block in Normal and the marks, a bar in Insert and an
underline in Replace. The host paints that shape with whatever thickness,
blink and colour its terminal uses. `selection_shape()` does the same for a
live mark, down to a block's rows and columns. Neither draws anything.

`/` and `?` open a search; letters grow the query and move the caret to each
match, `Enter` keeps it and `Esc` returns to where the search began. A query
never writes to the buffer. `n` and `N` repeat the last one in either
direction. Inside a live search `M-p` and `M-n` walk the confirmed queries,
newest first, so a search already made need not be typed again; the recalled
text keeps the current prompt and direction. A query is literal by default,
matched with `pearl-text`'s `find` in characters and not bytes. Starting it
with `\v` switches to `pearl-text`'s shared lite pattern dialect; the prefix
stays in the drawn prompt, and `n`, `N` and `:s` use the same switch. A host
reads `query()` to draw the prompt: the editor owns the query, the host owns
the screen.

`gg`, `G`, named marks, searches, `*`, `#` and `%` leave a jump on a history
the editor keeps: `C-o` walks back, `C-i` walks forward, and `''` returns to
the last jump. A terminal sends `C-i` as Tab, which is free in Normal but
still ends an insert; a new jump drops the way forward. Short jumps such as
`h`, `j`, `w` and `f` are not recorded, so walking across a line does not
push the history around.

`*` and `#` take the word under the caret as the query and hand it to the
same search, forward or backward; what they set, `n` and `N` repeat. `>>` and
`<<` indent or outdent whole lines, taking a count of lines or every line a
mark touches. Neither needs more of the host than the keys it already sends.
`v` and `V` mark characters and whole lines; `C-v` marks a rectangle of rows
and columns, `o` trades its corners, and `I`/`A` write the same words before
or after the block on every line. `d`, `y`, `c` and the case verbs take only
the marked columns. `gv` marks the last selection again, keeping both ends
and whether it was characters, lines or a block, so an escape or an operator
that consumed the mark does not make the hand select it twice.
A block `y` keeps its columns in the register with breaks between the rows;
`p` puts them back after the caret column, `P` before it. Both leave rows
past the end of the draft alone. A word or a line register still pastes as
one run of text.
In character Visual mode, `i` and `a` select text objects: `viw` marks a word,
`vaW` includes adjacent blanks, and `vi)` marks the inside of parentheses.
Either half of a pair names it. On a selection, `U`, `u` and `~` change case
and `x` deletes the selection.

`W`, `B` and `E` move to the next start, previous start and end of a WORD:
only whitespace separates WORDs, so `a.b` is one. Operators take these motions
and `h`, `l` and `0` too. Counts multiply: `2d2W` cuts four WORDs into one
register entry. `cW` leaves the following blanks and `dE` includes the last
character. `d0` deletes back to the start of the line.

`gU`, `gu` and `g~` change case over a motion, a text object, a whole line
(`gUU`) or the current mark. They rewrite the span without killing it: no
register is touched and no insert begins.

`R` writes over characters in place, the way `r` writes over just one: a
character takes the one under the caret and the caret steps past it, without
pushing the rest of the line along. A line break is never covered -- at the
edge of a line the new character is written before it -- and `Backspace`
steps back over what was written without taking it away. `Esc` returns to
Normal and `.` repeats a finished session.

`ys` puts a pair around a target, so `ysiw"` wraps the word under the caret
and `ysaw(` wraps it with the blank beside it. A motion names the target too,
and a delimiter may be either half of a pair: `ds(` and `ds)` both take the
parentheses at the caret away, and `cs"'` turns double quotes into single
ones. A delimiter that names no pair writes nothing.

`:s/old/new` and `:%s/old/new` write a replacement over every match, on the
caret's line or in the whole draft. The two halves stay separate in `Query`,
so a host reads `prompt`, `text` and `replacement()` and draws the command
line without guessing where one half ends. `Enter` writes, `Esc` calls the
whole thing off. Matches are found with `pearl-text`'s `find_all`, so a
Chinese replacement counts characters; an empty search writes nothing.

Vim's words are not the plain field's words: `w`, `b` and `e` treat a run
of letters, digits and underscores as one word and a run of any other
non-blank as another, which is why they live in this crate and not in
`pearl-text`. `d3w` works as it does there: a number between the operator
and its target is the target's count.

`+` and `-` move to the first non-blank of the next and previous line, and
the pair objects also accept `ib`/`ab` for parentheses and `iB`/`aB` for
braces. Ex takes `:d` and `:y` on a line, range or `%`.

`gi` returns to the place Insert mode last stopped and starts writing there,
and `@:` repeats the last Ex command.

`o` in Visual and Visual Line swaps the two ends of the mark, and `g;` / `g,`
walk backward and forward through the places last changed.

`gj` and `gk` move by displayed rows after wrapping at the host's width; `j`
and `k` are the logical-line version. Insert `C-a` puts back the text typed in
the last Insert session. `C-y` and `C-e` copy the character at the caret's
column from the line above or below.

`gj` and `gk` move by screen rows while `j` and `k` keep the column the hand
started in across shorter lines; a block mark shifts its whole line run with
`>` or `<`. In Insert `C-y` and `C-e` copy the character at the caret's column
from the line above or below. Deletes fill the numbered registers `"1` to
`"9`, and `:noh` turns the last search's matches off until a new search.
`completion_says()` names the current `C-n`/`C-p` candidates for a host.

`(` and `)` move to the previous and next sentence, and `is`/`as` take a
sentence as a text object. `g*` and `g#` search the word under the caret
without word edges, while `*` and `#` keep them. `gn` marks the next match of
the last search and also works after an operator (`dgn`, `cgn`).

In Insert, `C-n` and `C-p` complete the word before the caret from the words
already in the draft. `:s` takes a line range (`:2,5s/old/new`), the flags
`c` (confirm each match with y, n, a, l or q) and `i` (fold case), and keeps
the completed command in a history walked with Up and Down. `&` repeats the
last substitution on the caret's line and `g&` on the whole draft. `C-a` and
`C-x` understand `0x` hexadecimal numbers as well as decimals and negative
numbers.

`{` and `}` step to the first line of the previous and next paragraph, their
blank runs skipped, and an operator takes the span across them: `d}` takes
to the next paragraph's first line. Both are jumps, so `C-o` walks back.
`C-a` and `C-x` add to and take from the first number on the caret's line;
a count is the amount, a leading zero keeps the number's width, and `.`
repeats the same change on the number the caret stayed on.

## Versions

`0.1.0` is the first release, and the shape is meant to hold. A `0.1.x`
release adds; it does not change what is already here.

`Command` grows when an editor learns a verb, and `Mode` grows when vim
gains one -- Replace arrived as `Mode::Replace`. `Register` grows when a register learns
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

## In the family

- **Built on:** [pearl-text](https://crates.io/crates/pearl-text) -- the buffer
  and the key vocabulary live there.
- **Used by:** [pearl-input](https://crates.io/crates/pearl-input),
  [pearl-ui](https://crates.io/crates/pearl-ui) in
  [pearl-agent](https://crates.io/crates/pearl-agent), and
  [pearl-keys-playground](https://crates.io/crates/pearl-keys-playground).

See [the family map](https://github.com/OverbearingPearl/pearl-agent#the-family) for the whole set.
