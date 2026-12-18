//! The default tables and the help text. A host is free to rebind any entry;
//! these are the keys the editor answers out of the box.
use pearl_text::{Code, Command, Encoding, Key, KeyMap, Unreachable};

/// Insert mode: the keys a text field answers, and the way back out.
pub fn insert() -> KeyMap {
    let mut map = KeyMap::new();
    for (key, command) in [
        (Key::ch('c').ctrl(), Command::CopySelection),
        (Key::ch('x').ctrl(), Command::KillSelection),
        (Key::ch('v').ctrl(), Command::Yank),
        (Key::new(Code::Backspace), Command::Backspace),
        (Key::new(Code::Delete), Command::Delete),
        (Key::new(Code::Left), Command::Left),
        (Key::new(Code::Right), Command::Right),
        (Key::new(Code::Up), Command::Up),
        (Key::new(Code::Down), Command::Down),
        (Key::new(Code::Home), Command::LineStart),
        (Key::new(Code::End), Command::LineEnd),
        (Key::escape(), Command::Normal),
    ] {
        map = map.bind(key, command);
    }
    clipboard(map)
}

fn clipboard(map: KeyMap) -> KeyMap {
    map.bind(Key::ch('c').ctrl().shift(), Command::CopySelection)
        .bind(Key::ch('x').ctrl().shift(), Command::KillSelection)
        .bind(Key::ch('v').ctrl().shift(), Command::PasteBefore)
}

/// Normal mode: the motions, the operators, the modes, undo and redo.
pub fn normal() -> KeyMap {
    let mut map = KeyMap::new();
    for (key, command) in [
        (Key::ch('h'), Command::Left),
        (Key::ch('l'), Command::Right),
        (Key::ch('j'), Command::Down),
        (Key::ch('k'), Command::Up),
        (Key::ch('0'), Command::LineStart),
        (Key::ch('$'), Command::LineEnd),
        (Key::ch('G'), Command::End),
        (Key::ch('v'), Command::Visual),
        (Key::ch('V'), Command::VisualLine),
        (Key::ch('x'), Command::Delete),
        (Key::ch('u'), Command::Undo),
        (Key::ch('r').ctrl(), Command::Redo),
        (Key::ch('p'), Command::Yank),
        (Key::ch('P'), Command::PasteBefore),
        (Key::ch('i'), Command::InsertMode),
        (Key::ch('a'), Command::Append),
        (Key::ch('I'), Command::InsertLineStart),
        (Key::ch('A'), Command::AppendLineEnd),
        (Key::ch('o'), Command::OpenBelow),
        (Key::ch('O'), Command::OpenAbove),
        (Key::ch('X'), Command::Backspace),
        (Key::escape(), Command::Cancel),
    ] {
        map = map.bind(key, command);
    }
    clipboard(map)
}

/// The bindings this editor's table carries that the terminal cannot deliver
/// as written, with the reason for each. A host prints its hints through this:
/// a chord the terminal folds into another key is not a key.
pub fn unreachable(encoding: Encoding) -> Vec<Unreachable> {
    let mut found = insert().unreachable(encoding);
    for entry in normal().unreachable(encoding) {
        if !found.iter().any(|seen| seen.key == entry.key) {
            found.push(entry);
        }
    }
    found
}

/// The keys this editor answers, in the order a hand meets them. They are the
/// editor's own document: a host decides whether to print them, and where.
pub fn help() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "i|a|I|A",
            "write here, after the caret, at the line's start and end",
        ),
        ("o|O", "open a line below and above"),
        (
            "C-w|C-u",
            "in Insert, erase the word before the caret, or to the line's start",
        ),
        ("C-r{a-z}", "in Insert, put a register's words at the caret"),
        (
            "C-o",
            "in Insert, run one Normal command and come back to writing",
        ),
        (
            "C-t|C-d",
            "in Insert, add or remove one indent unit on the line",
        ),
        ("Esc", "stop writing"),
        ("h|j|k|l", "one character left, down, up, right"),
        (
            "w|b|e|0|$|^",
            "the next and last word, a word back, the line's start, end and first letter",
        ),
        (
            "W|B|E",
            "next WORD, previous WORD, end of WORD; punctuation stays with the letters",
        ),
        (
            "f|F|t|T",
            "find a character on this line, on it or just before it",
        ),
        (";|,", "repeat the last find, or go the other way"),
        (
            "/|?",
            "search forward or back; start the query with \\v for a pattern, Enter confirms, Esc cancels",
        ),
        ("n|N", "find the query again, going the other way with N"),
        ("M-p|M-n", "in a search, recall older or newer queries"),
        (
            ":{line}",
            "put the caret on the first character of that line",
        ),
        (
            ":s/old/new|:%s/old/new",
            "replace every match on this line or in the whole draft",
        ),
        ("m{a-z}", "plant a mark the caret can come back to"),
        ("`{a-z}|'{a-z}", "jump to a mark, or to its line's start"),
        ("''|``", "go back to the last jump, the way C-o does"),
        (
            "C-o|C-i",
            "walk back and forward through jumps; Tab is C-i in Normal",
        ),
        (
            "i|a + w|W|p|\"|'|(|[|{",
            "inner or around a word, WORD, paragraph or pair, after a verb or in Visual",
        ),
        (
            "ys + object + pair",
            "wrap a word or object: ysiw\" wraps the word in quotes",
        ),
        ("ds + pair", "take away the pair at the caret: ds(, ds\""),
        ("cs + old + new", "change one pair into another: cs\"'"),
        ("%", "hop to the other half of the pair under the caret"),
        ("*|#", "search the word under the caret, forward or back"),
        (
            ">>|<<",
            "indent or outdent the line, the count of lines, or the marked lines",
        ),
        ("{ | }", "the start of the previous and the next paragraph"),
        (
            "C-a|C-x",
            "add to or take from the number at the caret; a count is the amount",
        ),
        ("J", "join the next line onto this one"),
        ("gJ", "join lines without adding or removing spaces"),
        ("r{char}", "replace the character under the caret"),
        (
            "R",
            "write over characters in place; Backspace steps back, Esc leaves",
        ),
        ("~", "turn the character's case over"),
        ("s", "erase under the caret and write there"),
        (
            "D|C",
            "take the words to the line's end, and write after them",
        ),
        ("gg|G", "the start and the end of the draft"),
        ("x|X", "erase under and before the caret"),
        ("dd|cc|yy", "take, change and copy the line"),
        (
            "p|P",
            "put words back after and before the caret, or a yanked block in columns",
        ),
        ("\"a-z", "copy into a register, and paste from it again"),
        (
            "C-c|C-x|C-v",
            "in Insert, copy, cut or paste the unnamed register",
        ),
        (
            "C-S-c|C-S-x|C-S-v",
            "copy, cut or paste without replacing the source",
        ),
        ("q{reg}", "record the keys that follow into a register"),
        ("@{reg}|@@", "play a register, and the one played last"),
        ("v", "pick the words a motion crosses"),
        ("V", "mark whole lines"),
        (
            "U|u|~|x",
            "in Visual, upper, lower, toggle case or delete the mark",
        ),
        ("dh|dl|d0", "erase left, right or back to the line's start"),
        (
            "C-v",
            "mark a rectangle; o swaps its corners, I/A write on every line",
        ),
        ("gv", "mark the last selection again, in the same mode"),
        (
            "gU|gu|g~",
            "upper, lower, or turn over the case of a motion, object, line or mark",
        ),
        (
            "gq",
            "reflow a motion, object, line (gqq) or mark into the host's width",
        ),
        (".", "do the last change again, with a count of your own"),
        ("u", "undo"),
        ("C-r", "put back what undo took"),
        (
            "C-j",
            "break the line, where the terminal tells it from C-m",
        ),
        ("Tab", "leave the words; Esc then puts them down"),
    ]
}
