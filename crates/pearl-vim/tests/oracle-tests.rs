//! Oracle stories: the same draft, caret and keys in real vim and in this
//! editor. A machine without vim skips them rather than failing.

use pearl_text::{Buffer, Key};
use pearl_vim::{Mode, Vim};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct VimOutcome {
    text: String,
    caret: usize,
}

fn offset_of(lines: &[&str], line: usize, col: usize) -> usize {
    lines
        .iter()
        .take(line)
        .map(|text| text.chars().count() + 1)
        .sum::<usize>()
        + col
}

fn real_vim(initial: &str, caret: usize, keys: &str) -> Option<VimOutcome> {
    let probe = Command::new("vim").arg("--version").output().ok()?;
    if !probe.status.success() {
        return None;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("pearl-oracle-{}-{id}", std::process::id()));
    let input = base.with_extension("txt");
    let output = base.with_extension("out");
    std::fs::write(&input, initial).ok()?;
    let lines: Vec<&str> = initial.split('\n').collect();
    let mut cursor_line = 1usize;
    let mut cursor_col = 0usize;
    let mut remaining = caret;
    for (index, text) in lines.iter().enumerate() {
        let len = text.chars().count();
        if remaining <= len {
            cursor_line = index + 1;
            cursor_col = remaining;
            break;
        }
        remaining -= len + 1;
    }
    let byte_col = lines[cursor_line - 1]
        .chars()
        .take(cursor_col)
        .map(char::len_utf8)
        .sum::<usize>();
    let out_path = output.to_string_lossy().to_string();
    let status = Command::new("vim")
        .args(["-Nu", "NONE", "-n", "-es", "-i", "NONE"])
        .arg(&input)
        .args(["-c", "set encoding=utf-8"])
        .arg("-c")
        .arg(format!("call cursor({}, {})", cursor_line, byte_col + 1))
        .arg("-c")
        .arg(format!("normal! {keys}"))
        .arg("-c")
        .arg(format!(
            "call writefile([line('.') . ',' . charcol('.')] + getline(1, '$'), '{}')",
            out_path
        ))
        .args(["-c", "qa!"])
        .status()
        .ok()?;
    let _ = status;
    let raw = std::fs::read_to_string(&output).unwrap_or_default();
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    if raw.is_empty() {
        return None;
    }
    let mut parts = raw.splitn(2, '\n');
    let first = parts.next()?;
    let (line, col) = first.split_once(',')?;
    let line: usize = line.parse().ok()?;
    let col: usize = col.parse().ok()?;
    let body = parts.next().unwrap_or("");
    let body = body.strip_suffix('\n').unwrap_or(body);
    let text = body.to_string();
    let body_lines: Vec<&str> = text.split('\n').collect();
    let caret = offset_of(&body_lines, line - 1, col - 1);
    Some(VimOutcome { text, caret })
}

fn local_vim(initial: &str, caret: usize, keys: &str) -> VimOutcome {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new(initial);
    buffer.set_caret(caret);
    for c in keys.chars() {
        let key = match c {
            '\x1b' => Key::escape(),
            '\r' => Key::enter(),
            '\x01' => Key::ch('a').ctrl(),
            '\x18' => Key::ch('x').ctrl(),
            '\x17' => Key::ch('w').ctrl(),
            '\x15' => Key::ch('u').ctrl(),
            other => Key::ch(other),
        };
        let map = vim.map();
        vim.handle(key, &mut buffer, &map);
    }
    VimOutcome {
        text: buffer.text().to_string(),
        caret: buffer.caret(),
    }
}

fn oracle(initial: &str, caret: usize, keys: &str) {
    let Some(real) = real_vim(initial, caret, keys) else {
        return;
    };
    let local = local_vim(initial, caret, keys);
    assert_eq!(
        local.text, real.text,
        "text differs from vim for {keys:?} on {initial:?} at {caret}"
    );
    assert_eq!(
        local.caret, real.caret,
        "caret differs from vim for {keys:?} on {initial:?} at {caret}"
    );
}

#[test]
fn vim_oracle_word_motions_and_operators() {
    oracle("one two three four", 0, "d2w");
    oracle("one two", 0, "dw");
    oracle("one two three", 0, "wdw");
    oracle("one two", 0, "x");
    oracle("one", 0, "rx");
}

#[test]
fn vim_oracle_lines_undo_and_insert() {
    oracle("one\ntwo", 0, "dd");
    oracle("one two", 0, "ciwX\x1b");
    oracle("abc", 0, "ixy\x1bu");
    oracle("one two three", 0, "w~");
}

#[test]
fn vim_oracle_pairs_and_visual() {
    oracle("a(b)c", 2, "di(");
    oracle("one two", 0, "viwd");
}

#[test]
fn vim_oracle_repeat_search_and_object_edges() {
    oracle("one two three four", 0, "dw.");
    oracle("x", 0, "iab\x1b0gic\x1b");
    oracle("say \"hello\" now", 5, "di\"");
    oracle("one\ntwo\nthree", 0, "Vjd");
    oracle("one two one", 0, "/two\r");
    oracle("one", 0, "A!\x1b");
    oracle("one", 0, "otwo\x1b");
}

#[test]
fn vim_oracle_linewise_put_and_change_edges() {
    oracle("one\ntwo", 0, "ddp");
    oracle("one two three", 0, "D");
    oracle("one two three", 0, "wdwP");
    oracle("one two\nthree", 0, "J");
}

#[test]
fn vim_oracle_cjk_word_motions_and_objects() {
    oracle("你好，世界。", 0, "w");
    oracle("你好，世界。", 0, "ww");
    oracle("你好，世界。", 0, "www");
    oracle("你好，世界。", 0, "e");
    oracle("你好，世界。", 0, "ee");
    oracle("你好，世界。", 5, "b");
    oracle("你好，世界。", 5, "bb");
    oracle("中文abc", 0, "w");
    oracle("中文abc", 0, "ww");
    oracle("中文abc", 0, "e");
    oracle("中文abc", 0, "ee");
    oracle("中文abc", 0, "yiw");
    oracle("你好，世界。", 0, "yiw");
    oracle("你好，世界。", 0, "viwd");
    oracle("你好，世界。", 0, "daw");
    oracle("你好，世界。", 0, "w~");
    oracle("你好，世界。", 0, "c2wX\x1b");
    oracle("你好1吗", 0, "w");
    oracle("你好1吗", 0, "ww");
    oracle("2001年", 0, "w");
    oracle("你好かな", 0, "w");
    oracle("你好かな", 0, "ww");
    oracle("你好한글", 0, "w");
    oracle("你好한글", 0, "ww");
    oracle("かなカナ", 0, "yiw");
    oracle("你好😀世界", 0, "w");
    oracle("你好😀世界", 0, "ww");
    oracle("你好😀世界", 0, "www");
    oracle("😀😀", 0, "yiw");
    oracle("「引用」文字", 0, "w");
    oracle("「引用」文字", 0, "ww");
    oracle("「引用」文字", 0, "www");
    oracle("「引用」文字", 0, "wwww");
    oracle("你好！！世界", 0, "w");
    oracle("你好！！世界", 0, "ww");
    oracle("你好！！世界", 0, "www");
}

#[test]
fn vim_oracle_cjk_sentence_keys_keep_their_ascii_rule() {
    oracle("第一句。第二句。", 0, ")");
    oracle("第一句。第二句。abc. def", 0, ")");
}
