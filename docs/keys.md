# The keys

Normal, Insert and Visual, and the verbs a paragraph is written with, as a
state machine.

Not the whole of Vim: the text objects are `iw`/`aw`, `iW`/`aW`, `ip`/`ap` and the common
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
one undo step, and each Normal command is one too. `C-g` in Insert, a chord vim never assigned there, hands the draft to
the person's own editor, returning `Outcome::Host(Command::ExternalEditor)`;
the process and the terminal are the host's, and the words stay put until it
brings them back. `Esc` leaves a Visual mark
without ending the session; while a count or a sequence is half typed it
cancels only that much and leaves the host's Cancel for a bare Normal escape.

In Insert, `C-c`, `C-x` and `C-v` copy a selection, cut it and paste. The
shifted chords also work in Normal and Visual, leaving Normal `C-v` and
`C-x` for block selection and decrement. The host supplies clipboard text
through `feed_words` and reads the unnamed register for copy and cut.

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
(`gUU`) or the current mark, without killing the span or starting an insert.

`R` writes over characters in place. A line break is never covered; `Backspace`
steps back over what was written; `Esc` returns to Normal and `.` repeats a
finished session.

`ys` puts a pair around a target (`ysiw"`), a delimiter may be either half of a
pair (`ds(` and `ds)`), and `cs"'` turns double quotes into single ones.

`:s/old/new` and `:%s/old/new` write a replacement over every match. The two
halves stay separate in `Query`, so a host reads `prompt`, `text` and
`replacement()` without guessing where one ends. Empty search writes nothing.

Vim's words are not the plain field's words: `w`, `b` and `e` run the
classes vim's `charclass()` gives, so the script decides what a word is.
A run of Han is one word, a run of hiragana, katakana or hangul each is
another, and letters, digits and underscores -- latin, greek, cyrillic,
full-width -- are one class together. A run of punctuation, CJK marks
included, is a word of its own, and the blanks between them are none. So
`w` on `你好，世界。` stops at `，`, and on `中文abc` it stops where the latin
begins. `d3w` works as it does there.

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

`{` and `}` step to the first line of the previous and next paragraph, and an
operator takes the span across them. Both are jumps. `C-a` and `C-x` add to and
take from the first number on the caret's line; a count is the amount, a leading
zero keeps the width, and `.` repeats on the number the caret stayed on.
