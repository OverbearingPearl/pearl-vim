//! Clipboard stories through the same key maps a host uses.
use pearl_text::{Buffer, Code, Key};
use pearl_vim::{Mode, Register, Vim};
use rstest::rstest;

fn press(vim: &mut Vim, buffer: &mut Buffer, key: Key) {
    vim.handle(key, buffer, &vim.map());
}

fn keys(vim: &mut Vim, buffer: &mut Buffer, keys: &str) {
    for c in keys.chars() {
        press(vim, buffer, Key::ch(c));
    }
}

fn draft(text: &str) -> (Vim, Buffer) {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.feed_words("界", false);
    let mut buffer = Buffer::new(text);
    buffer.set_caret(0);
    (vim, buffer)
}

fn unnamed(vim: &Vim) -> Option<&str> {
    vim.registers().get(&'"').and_then(Register::text)
}

#[rstest]
#[case("p", "a界bc", 1)]
#[case("P", "界abc", 0)]
fn given_words_when_put_then_the_caret_covers_the_last_letter(
    #[case] key: &str,
    #[case] expected: &str,
    #[case] caret: usize,
) {
    let (mut vim, mut buffer) = draft("abc");
    keys(&mut vim, &mut buffer, key);
    assert_eq!(buffer.text(), expected);
    assert_eq!(buffer.caret(), caret);
}

#[rstest]
#[case("2yy", "a\nb\nc")]
#[case("2dd", "c")]
fn given_three_lines_when_two_are_taken_then_both_reach_the_named_register(
    #[case] verb: &str,
    #[case] expected: &str,
) {
    let (mut vim, mut buffer) = draft("a\nb\nc");
    keys(&mut vim, &mut buffer, "\"a");
    keys(&mut vim, &mut buffer, verb);
    assert_eq!(
        vim.registers().get(&'a').and_then(Register::text),
        Some("a\nb\n")
    );
    assert_eq!(buffer.text(), expected);
}

#[rstest]
#[case("v", "p", "界bc\ndef", "a")]
#[case("vll", "P", "界c\ndef", "界")]
#[case("V", "p", "界\ndef", "abc\n")]
#[case("V", "P", "界\ndef", "界")]
fn given_a_visual_mark_when_pasted_over_then_only_lowercase_put_exchanges_words(
    #[case] mark: &str,
    #[case] put: &str,
    #[case] expected: &str,
    #[case] kept: &str,
) {
    let (mut vim, mut buffer) = draft("abc\ndef");
    keys(&mut vim, &mut buffer, mark);
    keys(&mut vim, &mut buffer, put);
    assert_eq!(buffer.text(), expected);
    assert_eq!(unnamed(&vim), Some(kept));
    assert_eq!(vim.mode(), Mode::Normal);
    assert!(!buffer.has_mark());
}

#[rstest]
fn given_a_rectangle_when_pasted_over_then_each_row_keeps_its_neighbours() {
    let (mut vim, mut buffer) = draft("abc\ndef");
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    keys(&mut vim, &mut buffer, "j");
    keys(&mut vim, &mut buffer, "p");
    assert_eq!(buffer.text(), "界bc\n界ef");
    assert_eq!(unnamed(&vim), Some("a\nd"));
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_visual_put_when_dot_arrives_then_it_replaces_the_same_width() {
    let (mut vim, mut buffer) = draft("abcdef");
    keys(&mut vim, &mut buffer, "vllPl");
    keys(&mut vim, &mut buffer, ".");
    assert_eq!(buffer.text(), "界界ef");
}

#[rstest]
fn given_a_named_counted_put_when_dot_has_a_count_then_it_replaces_the_old_count() {
    let (mut vim, mut buffer) = draft("ab");
    keys(&mut vim, &mut buffer, "\"ayl\"a2p");
    keys(&mut vim, &mut buffer, "3.");
    assert_eq!(buffer.text(), "aaaaaab");
}

#[rstest]
fn given_a_large_counted_put_when_undone_then_the_whole_put_is_gone() {
    let (mut vim, mut buffer) = draft("ab");
    vim.feed_words(&"é".repeat(32768), false);
    keys(&mut vim, &mut buffer, "32p");
    assert_eq!(buffer.text().len(), 2097154);
    keys(&mut vim, &mut buffer, "u");
    assert_eq!(buffer.text(), "ab");
}

#[rstest]
#[case('c', "abcd", "bc")]
#[case('x', "ad", "bc")]
#[case('v', "aXd", "X")]
fn given_an_insert_selection_when_a_native_shortcut_arrives_then_it_uses_the_unnamed_register(
    #[case] key: char,
    #[case] expected: &str,
    #[case] kept: &str,
) {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("abcd");
    buffer.set_caret(3);
    buffer.set_mark(1);
    vim.feed_words("X", false);
    press(&mut vim, &mut buffer, Key::ch(key).ctrl());
    assert_eq!(buffer.text(), expected);
    assert_eq!(unnamed(&vim), Some(kept));
    assert_eq!(vim.mode(), Mode::Insert);
}

#[rstest]
fn given_a_yank_when_insert_backspace_arrives_then_the_yank_survives() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("abc");
    vim.feed_words("X", false);
    press(&mut vim, &mut buffer, Key::new(Code::Backspace));
    assert_eq!(unnamed(&vim), Some("X"));
}

#[rstest]
fn given_a_visual_line_when_native_cut_arrives_then_the_whole_line_is_taken() {
    let (mut vim, mut buffer) = draft("one\ntwo");
    keys(&mut vim, &mut buffer, "V");
    press(&mut vim, &mut buffer, Key::ch('x').ctrl().shift());
    assert_eq!(buffer.text(), "two");
    assert_eq!(unnamed(&vim), Some("one\n"));
}

#[rstest]
fn given_a_large_unicode_put_when_finished_then_the_caret_is_on_its_last_letter() {
    let (mut vim, mut buffer) = draft("a\nb");
    vim.feed_words(&"界".repeat(65536), false);
    keys(&mut vim, &mut buffer, "p");
    assert_eq!(buffer.caret(), 65536);
    assert!(buffer.text().ends_with("界\nb"));
}

#[rstest]
fn given_a_large_line_when_moved_to_its_end_then_the_caret_stays_off_the_break() {
    let (mut vim, mut buffer) = draft(&format!("{}\nb", "é".repeat(65536)));
    keys(&mut vim, &mut buffer, "$");
    assert_eq!(buffer.caret(), 65535);
}

#[rstest]
fn given_a_paste_while_typing_when_dot_arrives_then_it_pastes_instead_of_marking_a_block() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("a");
    vim.feed_words("X", false);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ".");
    assert_eq!(buffer.text(), "aXX");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_named_source_when_put_over_a_mark_then_only_the_unnamed_register_changes() {
    let (mut vim, mut buffer) = draft("abcd");
    keys(&mut vim, &mut buffer, "\"ayllvll");
    keys(&mut vim, &mut buffer, "\"ap");
    assert_eq!(buffer.text(), "aad");
    assert_eq!(unnamed(&vim), Some("bc"));
    assert_eq!(
        vim.registers().get(&'a').and_then(Register::text),
        Some("a")
    );
}

#[rstest]
fn given_an_oversized_count_when_put_then_the_selection_and_source_are_untouched() {
    let (mut vim, mut buffer) = draft("abc");
    keys(&mut vim, &mut buffer, "v999999999999999999999999");
    keys(&mut vim, &mut buffer, "p");
    assert_eq!(buffer.text(), "abc");
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!(unnamed(&vim), Some("界"));
}

#[rstest]
fn given_a_block_spanning_a_short_row_when_yanked_then_the_row_keeps_its_place() {
    let (mut vim, mut buffer) = draft("abc\nx\ndef");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    keys(&mut vim, &mut buffer, "jj");
    keys(&mut vim, &mut buffer, "y");
    assert_eq!(unnamed(&vim), Some("b\n\ne"));
}

#[rstest]
fn given_a_yank_followed_by_a_cut_when_zero_is_put_then_the_yank_returns() {
    let (mut vim, mut buffer) = draft("abc");
    keys(&mut vim, &mut buffer, "yllx");
    keys(&mut vim, &mut buffer, "\"0P");
    assert_eq!(buffer.text(), "aac");
    assert_eq!(unnamed(&vim), Some("b"));
}

#[rstest]
fn given_a_yank_when_cut_to_the_black_hole_then_the_cut_is_not_stored() {
    let (mut vim, mut buffer) = draft("abc");
    keys(&mut vim, &mut buffer, "\"_x");
    assert_eq!(buffer.text(), "bc");
    assert_eq!(unnamed(&vim), Some("界"));
    assert!(!vim.registers().contains_key(&'_'));
}

#[rstest]
fn given_a_named_yank_when_uppercase_is_used_then_the_new_words_append() {
    let (mut vim, mut buffer) = draft("abc");
    keys(&mut vim, &mut buffer, "\"ayll");
    keys(&mut vim, &mut buffer, "\"Ayl");
    assert_eq!(
        vim.registers().get(&'a').and_then(Register::text),
        Some("ab")
    );
    assert_eq!(unnamed(&vim), Some("界"));
}

#[rstest]
fn given_a_put_repeated_with_a_new_count_when_dot_arrives_then_the_new_count_sticks() {
    let (mut vim, mut buffer) = draft("a");
    keys(&mut vim, &mut buffer, "2p3.");
    keys(&mut vim, &mut buffer, ".");
    assert_eq!(buffer.text(), "a界界界界界界界界");
}

#[rstest]
fn given_a_linewise_source_when_put_on_a_line_mark_then_it_replaces_not_appends() {
    let (mut vim, mut buffer) = draft("one\ntwo\nthree");
    vim.feed_words("  new", true);
    keys(&mut vim, &mut buffer, "jV");
    keys(&mut vim, &mut buffer, "p");
    assert_eq!(buffer.text(), "one\n  new\nthree");
    assert_eq!(buffer.caret(), 6);
    assert_eq!(unnamed(&vim), Some("two\n"));
}

#[rstest]
fn given_a_visual_line_put_when_repeated_then_it_replaces_the_next_line() {
    let (mut vim, mut buffer) = draft("one\ntwo\nthree");
    keys(&mut vim, &mut buffer, "VPj");
    keys(&mut vim, &mut buffer, ".");
    assert_eq!(buffer.text(), "界\n界\nthree");
}

#[rstest]
fn given_a_visual_mark_when_native_paste_arrives_then_the_clipboard_survives() {
    let (mut vim, mut buffer) = draft("abc");
    keys(&mut vim, &mut buffer, "vll");
    press(&mut vim, &mut buffer, Key::ch('v').ctrl().shift());
    assert_eq!(buffer.text(), "界c");
    assert_eq!(unnamed(&vim), Some("界"));
}

#[rstest]
fn given_a_copy_while_typing_when_paste_is_repeated_then_it_replays_in_insert() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("ab");
    buffer.set_mark(0);
    press(&mut vim, &mut buffer, Key::ch('c').ctrl());
    buffer.clear_mark();
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ".");
    assert_eq!(buffer.text(), "abaabb");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_cut_rectangle_when_undone_then_every_row_returns_together() {
    let (mut vim, mut buffer) = draft("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    keys(&mut vim, &mut buffer, "jjd");
    assert_eq!(buffer.text(), "ne\nwo\nhree");
    keys(&mut vim, &mut buffer, "u");
    assert_eq!(buffer.text(), "one\ntwo\nthree");
    assert_eq!(unnamed(&vim), Some("o\nt\nt"));
}
