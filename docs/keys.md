# The keys

Normal, Insert and Visual, and the verbs a paragraph is written with, as a
state machine.

Not the whole of Vim: the text objects are `iw`/`aw`, `ip`/`ap` and the common
pairs (`i"`/`a"`, `i(`/`a(`, and the same for `'`, `[` and `{`); tags are not
here. `%` hops to the other half of a pair, `*`/`#` search the word under the
caret, and `>>`/`<<` indent or outdent whole lines by four spaces. `:s/old/new`
replaces every match on the current line, `:%s/old/new` in the whole draft.
What is here is the shape — a mode decides what a key means, an operator takes a
target, a count repeats it, `.` does the last change again — because that shape
is what a person's hands remember.

`q{register}` records keys and `@{register}` plays them; a replay stops where
a command is meant for the host, because a macro that submits a task is a task
nobody asked for.

`Register` is an enum rather than a string because a vim register holds more
than words: it holds keys too. Words remember whether they came from whole
lines, which is the difference `p` acts on — `yy` then `p` opens a line and a
marked run then `p` goes in at the caret. Keys are a macro, and pasting one
plays it. `"` names the register a verb writes to or pastes from; `"` alone is
the unnamed one.

The buffer it edits is `pearl-text`'s; the terminal that shows it belongs to
whoever drives this crate. `cursor_shape()` gives a block in Normal and the
marks, a bar in Insert and an underline in Replace. `selection_shape()` does the
same for a live mark, down to a block's rows and columns. Neither draws
anything.

`/` and `?` open a search; letters grow the query and move the caret to each
match, `Enter` keeps it and `Esc` returns to where the search began. A query
never writes to the buffer. `n` and `N` repeat the last one in either direction.
Inside a live search `M-p` and `M-n` walk the confirmed queries, newest first.
The search is `pearl-text`'s `find`; a leading `\v` opts into its lite pattern
dialect (see `pearl-text`'s `docs/search.md`). A host reads `query()` to draw
the prompt.

`gg`, `G`, named marks, searches, `*`, `#` and `%` leave a jump on a history the
editor keeps: `C-o` walks back, `C-i` walks forward, and `''` returns to the last
jump. A terminal sends `C-i` as Tab, which is free in Normal but still ends an
insert. Short jumps such as `h`, `j`, `w` and `f` are not recorded.

`v` and `V` mark characters and whole lines; `C-v` marks a rectangle, `o`
trades its corners, and `I`/`A` write the same words before or after the block
on every line. `d`, `y`, `c` and the case verbs take only the marked columns.
`gv` marks the last selection again. A block `y` keeps its columns with breaks
between rows; `p` puts them back one row at a time.

`gU`, `gu` and `g~` change case over a motion, a text object, a whole line
(`gUU`) or the current mark, without killing the span or starting an insert.

`R` writes over characters in place. A line break is never covered; `Backspace`
steps back over what was written; `Esc` returns to Normal and `.` repeats a
finished session.

`ys` puts a pair around a target (`ysiw"`), a delimiter may be either half of a
pair (`ds(` and `ds)`), and `cs"'` turns double quotes into single ones.

`:s/old/new` and `:%s/old/new` write a replacement over every match. The two
halves stay separate in `Query`, so a host reads `prompt`, `text` and
`replacement()` without guessing where one ends. Empty search writes nothing.

Vim's words are not the plain field's words: `w`, `b` and `e` treat a run of
letters, digits and underscores as one word and a run of any other non-blank as
another. `d3w` works as it does there.

`{` and `}` step to the first line of the previous and next paragraph, and an
operator takes the span across them. Both are jumps. `C-a` and `C-x` add to and
take from the first number on the caret's line; a count is the amount, a leading
zero keeps the width, and `.` repeats on the number the caret stayed on.
