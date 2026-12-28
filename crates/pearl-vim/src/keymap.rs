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
        // The one chord Insert needs a host for: a terminal and a process are
        // the host's, so the key names the verb and the words stay put. `C-g`
        // is unused in Insert, and it holds no Option key, which a mac
        // composes into an accent before the terminal ever sees a key.
        (Key::ch('g').ctrl(), Command::ExternalEditor),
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
            "C-w|C-u|C-r|C-n|C-p",
            "Insert: erase word/line start, register, complete; C-o command, C-t/C-d indent",
        ),
        (
            "C-g",
            "Insert: edit the draft in the system editor; a host runs $VISUAL or $EDITOR",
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
            "search forward or back; \\v pattern, Enter keeps, Esc cancels",
        ),
        (
            "n|N|gn|M-p|M-n",
            "find again; gn marks next match; M-p/M-n recall",
        ),
        (
            ":{line}",
            "line jump; :a,b ranges; Up/Down recall Ex history",
        ),
        (
            ":s/old/new|:%s/old/new",
            "replace on line/range/draft; /c /i",
        ),
        ("m{a-z}", "plant a mark the caret can come back to"),
        ("`{a-z}|'{a-z}", "jump to a mark, or to its line's start"),
        (
            "C-o|C-i|''|``",
            "walk jumps back and forward; quotes return to the last jump",
        ),
        (
            "i|a + w|W|p|s|\"|'|(|[|{",
            "inner/around word, WORD, sentence, paragraph or pair; after a verb or Visual",
        ),
        (
            "ys + object + pair",
            "wrap a word or object: ysiw\" wraps the word in quotes",
        ),
        ("ds + pair", "take away the pair at the caret: ds(, ds\""),
        ("cs + old + new", "change one pair into another: cs\"'"),
        ("%", "hop to the other half of the pair under the caret"),
        (
            "*|#|g*|g#",
            "search the word under the caret, whole or inside a word",
        ),
        (
            ">>|<<",
            "indent or outdent the line, the count of lines, or the marked lines",
        ),
        ("(|)|{ | }", "start of previous/next sentence and paragraph"),
        (
            "C-a|C-x",
            "add to or take from the number at the caret; a count is the amount",
        ),
        ("J|gJ", "join the next line, with or without adding spaces"),
        ("r{char}|R", "replace one character or write over in place"),
        (
            "~|gU|gu|g~",
            "change the case of a character, motion, object, line or mark",
        ),
        (
            "s|D|C",
            "erase under the caret or to line end, and write there",
        ),
        ("gg|G", "the start and the end of the draft"),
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
        (
            "x|X|dh|dl|d0",
            "erase under/before the caret, left, right or to line start",
        ),
        (
            "C-v",
            "mark a rectangle; o swaps its corners, I/A write on every line",
        ),
        ("gv", "mark the last selection again, in the same mode"),
        (
            "gq",
            "reflow a motion, object, line (gqq) or mark into the host's width",
        ),
        (
            ".|&|g&",
            "do the last change or substitute again, line or draft",
        ),
        ("u", "undo"),
        ("C-r", "put back what undo took"),
        (
            "Tab|C-j",
            "Tab leaves the words, Esc puts them down; C-j breaks the line",
        ),
    ]
}

/// The same keys as [`help`], with their meanings in Chinese for a host that
/// draws its help in that language.
pub fn help_zh() -> Vec<(&'static str, &'static str)> {
    let meanings: [&'static str; 49] = [
        "在这里写：光标后、行首和行尾",
        "在下方或上方开一行",
        "插入模式：删词/行首、寄存器、补全；C-o 执行命令，C-t/C-d 缩进",
        "插入模式：在系统编辑器中编辑草稿；由宿主运行 $VISUAL 或 $EDITOR",
        "停止写入",
        "左、下、上、右移动一个字符",
        "下一个/上一个词、行首、行尾、第一个非空白",
        "下一个/上一个 WORD、WORD 末尾；标点随字母",
        "在本行查找字符，停在该字符上或它前面",
        "重复上次查找，或反向查找",
        "向前/向后搜索；\\v 正则，Enter 确认，Esc 取消",
        "再次查找；gn 选中下一个匹配；M-p/M-n 回忆搜索",
        "跳到指定行；:a,b 行范围；Up/Down 回忆 Ex 历史",
        "替换当前行/范围/全文；/c 确认，/i 忽略大小写",
        "设置标记，之后可跳回",
        "跳到标记处，或该行行首",
        "跳转历史前进/后退；引号返回上次跳转",
        "内部/周围文本对象：词、WORD、句子、段落或配对；也可用于操作符或 Visual",
        "给词或对象加配对符号：ysiw\" 给词加引号",
        "删除光标处的配对符号：ds(、ds\"",
        "把一种配对换成另一种：cs\"'",
        "跳到光标处配对的另一半",
        "搜索光标下的词，整词或词内匹配",
        "缩进或反缩进行、计数行或已标记行",
        "上一/下一句和段的开头",
        "增加或减少光标处数字；计数是步长",
        "连接下一行，可加或不加空格",
        "替换一个字符，或原地覆盖写入",
        "切换字符、动作、对象、行或标记的大小写",
        "删除光标处到行尾并写入；s 删除后写入",
        "跳到草稿开头和结尾",
        "删除、修改或复制整行",
        "把词放到光标后/前，或按列粘贴块",
        "复制到寄存器，并从该寄存器粘贴",
        "插入模式：复制、剪切或粘贴未命名寄存器",
        "复制、剪切或粘贴，且不替换源内容",
        "把后续按键录制到寄存器",
        "播放寄存器，或播放上次的寄存器",
        "选中动作经过的词",
        "标记整行",
        "Visual 中：大写、小写、切换大小写或删除选区",
        "删除光标处/前、左、右或到行首",
        "标记矩形；o 交换角，I/A 在每行写入",
        "重新选中上次的选区，保持同模式",
        "把动作、对象、行 (gqq) 或选区重排到宿主宽度",
        "重复上次修改或替换，当前行或全文",
        "撤销",
        "重做撤销",
        "Tab 离开输入，Esc 放下草稿；C-j 换行",
    ];
    let rows = help();
    assert_eq!(
        rows.len(),
        meanings.len(),
        "every help row needs a translation"
    );
    rows.into_iter()
        .zip(meanings)
        .map(|((keys, _), zh)| (keys, zh))
        .collect()
}
