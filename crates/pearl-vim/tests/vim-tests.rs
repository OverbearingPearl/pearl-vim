//! Stories of Vim's modes: what a key means depends on the mode, and the
//! operators take the line or the marked words.

use pearl_text::{Buffer, Code, Command, Key, Outcome};
use pearl_vim::{CursorShape, Mode, Register, SelectionShape, Vim};
use rstest::rstest;

fn press(vim: &mut Vim, buffer: &mut Buffer, key: Key) -> Outcome {
    let map = vim.map();
    vim.handle(key, buffer, &map)
}

/// What the register the story names holds, if it holds anything.
fn register(vim: &Vim, name: char) -> Option<&str> {
    vim.registers().get(&name).and_then(Register::text)
}

/// Type the keys a story writes as characters.
fn keys(vim: &mut Vim, buffer: &mut Buffer, typed: &str) {
    for c in typed.chars() {
        press(vim, buffer, Key::ch(c));
    }
}

#[rstest]
fn given_a_draft_being_typed_when_escape_arrives_then_the_keys_are_back_in_normal_mode() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::escape()),
        Outcome::Handled
    );
    assert_eq!(vim.mode(), Mode::Normal);
    press(&mut vim, &mut buffer, Key::ch('0'));
    assert_eq!(buffer.caret(), 0, "0 did not move to the start of the line");
}

#[rstest]
fn given_normal_mode_when_dd_arrives_then_the_line_is_gone_and_in_the_register() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("first\nsecond\nthird");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(8); // inside "second"
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(vim.pending(), Some('d'), "d did not wait for its target");
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(buffer.text(), "first\nthird");
    assert_eq!(register(&vim, '"'), Some("second\n"));
}

#[rstest]
fn given_a_leading_quote_when_a_register_name_is_typed_then_the_host_can_see_it() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    press(&mut vim, &mut buffer, Key::ch('"'));
    assert_eq!(
        vim.named_register(),
        None,
        "the name itself is not a choice"
    );
    press(&mut vim, &mut buffer, Key::ch('a'));
    assert_eq!(vim.named_register(), Some('a'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    assert_eq!(vim.named_register(), None, "the verb consumed the prefix");
}

#[rstest]
fn given_marked_words_when_y_arrives_then_they_are_copied_and_the_mode_is_normal() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('v'));
    assert_eq!(vim.mode(), Mode::Visual);
    press(&mut vim, &mut buffer, Key::ch('w'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    assert_eq!(register(&vim, '"'), Some("two "));
    assert_eq!(buffer.text(), "one two three", "y took the words away");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_normal_mode_when_o_arrives_then_a_line_opens_below_and_insert_is_back() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one");
    press(&mut vim, &mut buffer, Key::escape());
    press(&mut vim, &mut buffer, Key::ch('o'));
    assert_eq!(buffer.text(), "one\n");
    assert_eq!(vim.mode(), Mode::Insert);
}

#[rstest]
fn given_gg_when_it_arrives_then_the_caret_is_at_the_first_character() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo");
    press(&mut vim, &mut buffer, Key::escape());
    press(&mut vim, &mut buffer, Key::ch('g'));
    assert_eq!(vim.pending(), Some('g'));
    press(&mut vim, &mut buffer, Key::ch('g'));
    assert_eq!(buffer.caret(), 0);
}

#[rstest]
fn given_a_host_that_binds_enter_to_submit_when_normal_mode_reads_it_then_the_host_is_handed_it() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("write a parser");
    press(&mut vim, &mut buffer, Key::escape());
    let map = vim.map().bind(Key::enter(), Command::Submit);
    assert_eq!(
        vim.handle(Key::enter(), &mut buffer, &map),
        Outcome::Host(Command::Submit)
    );
    assert_eq!(buffer.text(), "write a parser");
}

#[rstest]
fn given_a_mode_when_its_table_is_read_then_it_names_that_modes_keys() {
    let typing = Vim::typing();
    assert_eq!(
        typing.map().on(Key::ch('h')),
        None,
        "Insert mode treats h as a letter"
    );
    let normal = Vim::starting_in(Mode::Normal);
    assert_eq!(normal.map().on(Key::ch('h')), Some(Command::Left));
}

#[rstest]
fn given_the_vim_help_when_it_is_read_then_it_names_the_modes_and_their_keys() {
    let rows = pearl_vim::help();
    let keys: Vec<&str> = rows.iter().map(|(keys, _)| *keys).collect();
    assert!(
        keys.contains(&"Esc"),
        "leaving Insert is not in the help: {keys:?}"
    );
    assert!(
        keys.contains(&"dd|cc|yy"),
        "the line verbs are not in the help: {keys:?}"
    );
    assert!(
        rows.iter().all(|(_, said)| !said.is_empty()),
        "a row has no sentence"
    );
}

#[rstest]
fn given_a_line_that_was_taken_back_when_control_r_arrives_then_the_line_goes_away_again() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('d'));
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(buffer.text(), "two");
    press(&mut vim, &mut buffer, Key::ch('u'));
    assert_eq!(buffer.text(), "one\ntwo", "the undo did not take it back");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('r').ctrl()),
        Outcome::Handled
    );
    assert_eq!(
        buffer.text(),
        "two",
        "putting the line forward again did nothing"
    );
}

#[rstest]
fn given_a_line_when_capital_v_arrives_then_the_whole_line_is_marked_and_the_next_one_joins_it() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('V')), Outcome::Handled);
    assert_eq!(vim.mode(), Mode::VisualLine);
    assert_eq!(
        buffer.selection(),
        Some((0, 4)),
        "V did not mark the line to its break"
    );
    press(&mut vim, &mut buffer, Key::ch('j'));
    assert_eq!(
        buffer.selection(),
        Some((0, 8)),
        "moving down did not take the next line into the mark"
    );
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(buffer.text(), "three", "the marked lines were not taken");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_line_that_was_copied_when_p_arrives_then_it_opens_a_line_of_its_own() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(4); // the middle line
    keys(&mut vim, &mut buffer, "yyp");
    assert_eq!(
        buffer.text(),
        "one\ntwo\ntwo\nthree",
        "p put the line inside the line it came from, not below it"
    );
}

#[rstest]
fn given_a_line_copied_on_the_last_line_when_p_arrives_then_it_opens_one_below() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "yyGp");
    assert_eq!(buffer.text(), "one\ntwo\nthree\none");
}

#[rstest]
fn given_a_line_copied_into_a_register_when_it_is_put_back_from_it_then_the_unnamed_one_is_still_empty()
 {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "\"ayy");
    assert_eq!(
        register(&vim, 'a'),
        Some("one\n"),
        "a does not hold the line"
    );
    assert_eq!(
        register(&vim, '"'),
        None,
        "the unnamed register was written too"
    );
    keys(&mut vim, &mut buffer, "j\"ap");
    assert_eq!(buffer.text(), "one\ntwo\none");
}

#[rstest]
fn given_marked_words_when_they_are_put_back_then_they_go_in_at_the_caret_as_words() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "vlly");
    assert_eq!(register(&vim, '"'), Some("on"));
    keys(&mut vim, &mut buffer, "P");
    assert_eq!(
        buffer.text(),
        "onone",
        "the words did not go in at the caret"
    );
}

#[rstest]
fn given_a_line_that_was_copied_when_capital_p_arrives_then_it_opens_above_the_line() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "yyjP");
    assert_eq!(buffer.text(), "one\none\ntwo\nthree");
}

#[rstest]
fn given_a_character_that_was_erased_when_capital_p_arrives_then_the_unnamed_register_holds_it() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "x");
    assert_eq!(buffer.text(), "ne");
    assert_eq!(
        register(&vim, '"'),
        Some("o"),
        "a motion's kill did not reach the unnamed register"
    );
    keys(&mut vim, &mut buffer, "P");
    assert_eq!(
        buffer.text(),
        "one",
        "P did not put the erased character back"
    );
}

#[rstest]
fn given_a_macro_that_was_recorded_when_it_is_played_then_it_writes_the_same_words_again() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    // q a : record into a.  A ! : append at the line's end.  Esc q : stop.
    keys(&mut vim, &mut buffer, "qaA!");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "q");
    assert_eq!(buffer.text(), "one!");
    let recorded = vim.registers().get(&'a');
    assert!(
        matches!(recorded, Some(Register::Keys(keys)) if keys.len() == 3),
        "the macro did not hold the three keys between q and q: {recorded:?}"
    );

    keys(&mut vim, &mut buffer, "@a");
    assert_eq!(buffer.text(), "one!!");
    keys(&mut vim, &mut buffer, "@@");
    assert_eq!(
        buffer.text(),
        "one!!!",
        "@@ did not replay the register last played"
    );
}

#[rstest]
fn given_a_macro_that_ends_in_a_host_command_when_it_is_played_then_the_macro_stops_there() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    // q b : record into b.  Esc : a command meant for the host.  q : stop.
    keys(&mut vim, &mut buffer, "qb");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "q");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('@')),
        Outcome::Handled,
        "@ did not wait for its register"
    );
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('b')),
        Outcome::Host(Command::Cancel),
        "the macro ran past a command meant for the host"
    );
}

#[rstest]
fn given_a_macro_that_plays_itself_when_it_is_played_then_it_stops_instead_of_running_forever() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    // q c : record into c.  @ c : replay itself when played.  q : stop.
    keys(&mut vim, &mut buffer, "qc@cq");
    keys(&mut vim, &mut buffer, "@c");
    assert_eq!(
        buffer.text(),
        "one",
        "a macro that plays itself ran away with the buffer"
    );
}

#[rstest]
fn given_a_macro_in_a_register_when_it_is_pasted_then_it_plays_like_a_replay() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    keys(&mut vim, &mut buffer, "qaA!");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "q");
    assert_eq!(buffer.text(), "one!");
    keys(&mut vim, &mut buffer, "\"ap");
    assert_eq!(
        buffer.text(),
        "one!!",
        "a paste from a macro's register did not play it"
    );
}

#[rstest]
fn given_a_number_before_a_motion_when_it_arrives_then_the_caret_moves_that_many_lines() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a\nb\nc\nd");
    buffer.first();
    keys(&mut vim, &mut buffer, "3j");
    assert_eq!(
        buffer.caret(),
        6,
        "3j did not move the caret three lines down"
    );
}

#[rstest]
fn given_a_number_before_x_when_it_arrives_then_that_many_characters_go() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("abcdef");
    buffer.first();
    keys(&mut vim, &mut buffer, "3x");
    assert_eq!(buffer.text(), "def", "3x did not take three characters");
    assert_eq!(register(&vim, '"'), Some("abc"));
}

#[rstest]
fn given_a_counted_deletion_when_undo_arrives_then_the_whole_span_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a猫βc");
    buffer.set_caret(1);
    keys(&mut vim, &mut buffer, "2x");
    keys(&mut vim, &mut buffer, "u");
    assert_eq!(buffer.text(), "a猫βc");
    assert_eq!(buffer.caret(), 1);
}

#[rstest]
#[case("9x", 2, "a\n\nb", "猫β")]
#[case("9X", 3, "a\nβ\nb", "猫")]
fn given_a_short_line_when_deleting_past_it_then_both_breaks_stay(
    #[case] command: &str,
    #[case] at: usize,
    #[case] expected: &str,
    #[case] taken: &str,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a\n猫β\nb");
    buffer.set_caret(at);
    keys(&mut vim, &mut buffer, command);
    assert_eq!(buffer.text(), expected);
    assert_eq!(register(&vim, '"'), Some(taken));
    assert_eq!(buffer.caret(), 2);
}

#[rstest]
fn given_indented_lines_when_gj_arrives_then_only_the_break_goes() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("茶 \n\t cup\nmore");
    buffer.first();
    keys(&mut vim, &mut buffer, "gJ");
    assert_eq!(buffer.text(), "茶 \t cup\nmore");
    assert_eq!(buffer.caret(), 2);
}

#[rstest]
fn given_three_lines_when_counted_gj_arrives_then_the_caret_marks_the_last_join() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("abc\n猫\nz\nmore");
    buffer.set_caret(1);
    keys(&mut vim, &mut buffer, "3gJ");
    assert_eq!(buffer.text(), "abc猫z\nmore");
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_a_counted_raw_join_when_undo_arrives_then_every_break_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a\n\nb");
    buffer.first();
    keys(&mut vim, &mut buffer, "3gJ");
    assert_eq!(buffer.text(), "ab");
    keys(&mut vim, &mut buffer, "u");
    assert_eq!(buffer.text(), "a\n\nb");
}

#[rstest]
fn given_a_number_before_a_play_when_it_arrives_then_the_macro_runs_that_many_times() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    keys(&mut vim, &mut buffer, "qaA!");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "q");
    // The recording itself typed one !, so three plays leave four.
    keys(&mut vim, &mut buffer, "3@a");
    assert_eq!(
        buffer.text(),
        "one!!!!",
        "3@a did not play the macro three times"
    );
}

#[rstest]
fn given_a_word_when_e_arrives_then_the_caret_is_on_its_last_letter() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('e'));
    assert_eq!(buffer.caret(), 2, "e did not stop at the end of the word");
    press(&mut vim, &mut buffer, Key::ch('e'));
    assert_eq!(
        buffer.caret(),
        6,
        "the second e did not reach the next word"
    );
}

#[rstest]
fn given_a_word_when_a_number_before_e_arrives_then_the_caret_is_at_the_last_of_that_many() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('3'));
    press(&mut vim, &mut buffer, Key::ch('e'));
    assert_eq!(buffer.caret(), 12, "3e did not stop at the third word");
}

#[rstest]
fn given_indented_words_when_caret_arrives_then_the_caret_is_on_the_first_letter() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("    one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(6);
    press(&mut vim, &mut buffer, Key::ch('^'));
    assert_eq!(buffer.caret(), 4, "^ did not stop at the first letter");
}

#[rstest]
fn given_two_lines_when_capital_j_arrives_then_they_are_one_line_with_a_space() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('J'));
    assert_eq!(buffer.text(), "one two\nthree");
}

#[rstest]
fn given_a_letter_at_the_caret_when_r_arrives_then_the_next_key_replaces_it() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('r'));
    assert_eq!(vim.pending(), Some('r'), "r did not wait for its letter");
    press(&mut vim, &mut buffer, Key::ch('-'));
    assert_eq!(buffer.text(), "-ne two");
    assert_eq!(vim.mode(), Mode::Normal, "r left normal mode");
}

#[rstest]
fn given_a_number_before_r_when_it_arrives_then_that_many_letters_are_replaced() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('3'));
    press(&mut vim, &mut buffer, Key::ch('r'));
    press(&mut vim, &mut buffer, Key::ch('-'));
    assert_eq!(buffer.text(), "--- two");
}

#[rstest]
fn given_a_lowercase_letter_when_tilde_arrives_then_it_is_upper_and_the_caret_moves_on() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('~'));
    assert_eq!(buffer.text(), "One two");
    assert_eq!(buffer.caret(), 1, "~ did not move past the letter");
}

#[rstest]
fn given_a_letter_at_the_caret_when_s_arrives_then_it_is_gone_and_insert_mode_is_on() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('s'));
    assert_eq!(vim.mode(), Mode::Insert);
    assert_eq!(buffer.text(), "ne two");
    assert_eq!(register(&vim, '"'), Some("o"));
}

#[rstest]
fn given_words_after_the_caret_when_capital_d_arrives_then_the_line_ends_there() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('D'));
    assert_eq!(buffer.text(), "one \nthree");
    assert_eq!(register(&vim, '"'), Some("two"));
}

#[rstest]
fn given_words_after_the_caret_when_capital_c_arrives_then_the_line_ends_there_and_insert_is_on() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('C'));
    assert_eq!(buffer.text(), "one \nthree");
    assert_eq!(vim.mode(), Mode::Insert);
}

#[rstest]
fn given_two_words_when_dw_arrives_then_the_first_word_and_its_space_are_gone() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('d'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.text(), "two");
    assert_eq!(register(&vim, '"'), Some("one "));
}

#[rstest]
fn given_four_words_when_d_and_a_number_and_w_arrive_then_that_many_words_are_gone() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("a b c d");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    for c in "d3w".chars() {
        press(&mut vim, &mut buffer, Key::ch(c));
    }
    assert_eq!(buffer.text(), "d", "d3w did not take three words");
}

#[rstest]
fn given_punctuation_between_words_when_w_arrives_then_it_is_its_own_word() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("foo.bar baz");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 3, "w did not stop on the punctuation");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 4, "w did not stop on the word after it");
}

#[rstest]
fn given_one_letter_marked_when_y_arrives_then_that_letter_is_copied() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    assert_eq!(
        register(&vim, '"'),
        Some("o"),
        "a mark that has not moved is one letter, as in vim"
    );
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_word_when_cw_arrives_then_only_the_word_goes_and_insert_begins() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('c'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(
        buffer.text(),
        "one  three",
        "cw left the blank that dw would have taken"
    );
    assert_eq!(vim.mode(), Mode::Insert);
    press(&mut vim, &mut buffer, Key::ch('X'));
    assert_eq!(buffer.text(), "one X three");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_line_when_f_arrives_then_the_caret_lands_on_the_next_match() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('f'));
    press(&mut vim, &mut buffer, Key::ch('o'));
    assert_eq!(buffer.caret(), 6, "f skipped the o under the caret");
}

#[rstest]
fn given_a_line_when_t_arrives_then_the_caret_lands_before_the_match() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('t'));
    press(&mut vim, &mut buffer, Key::ch('o'));
    assert_eq!(buffer.caret(), 5, "t stopped short of the next o");
}

#[rstest]
fn given_a_line_when_capital_f_arrives_then_the_caret_lands_on_the_previous_match() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(8);
    press(&mut vim, &mut buffer, Key::ch('F'));
    press(&mut vim, &mut buffer, Key::ch('t'));
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_a_line_when_capital_t_arrives_then_the_caret_lands_after_the_previous_match() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(8);
    press(&mut vim, &mut buffer, Key::ch('T'));
    press(&mut vim, &mut buffer, Key::ch('t'));
    assert_eq!(buffer.caret(), 5, "T stopped after the previous t");
}

#[rstest]
fn given_a_recent_find_when_semicolon_arrives_then_it_repeats_in_the_same_direction() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two mono");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('f'));
    press(&mut vim, &mut buffer, Key::ch('o'));
    assert_eq!(buffer.caret(), 6);
    press(&mut vim, &mut buffer, Key::ch(';'));
    assert_eq!(buffer.caret(), 9);
}

#[rstest]
fn given_a_recent_backward_find_when_comma_arrives_then_it_repeats_the_other_way() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(6);
    press(&mut vim, &mut buffer, Key::ch('F'));
    press(&mut vim, &mut buffer, Key::ch('o'));
    assert_eq!(buffer.caret(), 0);
    press(&mut vim, &mut buffer, Key::ch(','));
    assert_eq!(buffer.caret(), 6, "comma repeated F in the same direction");
}

#[rstest]
fn given_a_find_with_no_match_on_the_line_when_it_repeats_then_the_caret_stays() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('f'));
    press(&mut vim, &mut buffer, Key::ch('n'));
    assert_eq!(buffer.caret(), 1);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('f')),
        Outcome::Handled,
        "the second f still waits for a target"
    );
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('n')),
        Outcome::Ignored,
        "a find never crossed the line break"
    );
    assert_eq!(buffer.caret(), 1);
}

#[rstest]
fn given_a_mark_set_with_m_when_the_mark_is_called_then_the_caret_returns() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('m'));
    press(&mut vim, &mut buffer, Key::ch('a'));
    buffer.set_caret(9);
    press(&mut vim, &mut buffer, Key::ch('`'));
    press(&mut vim, &mut buffer, Key::ch('a'));
    assert_eq!(buffer.caret(), 4, "the mark did not remember the caret");
}

#[rstest]
fn given_a_mark_set_with_m_when_the_line_mark_is_called_then_the_caret_returns_to_its_start() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(8);
    press(&mut vim, &mut buffer, Key::ch('m'));
    press(&mut vim, &mut buffer, Key::ch('a'));
    buffer.set_caret(10);
    press(&mut vim, &mut buffer, Key::ch('\''));
    press(&mut vim, &mut buffer, Key::ch('a'));
    assert_eq!(buffer.caret(), 8, "the line mark went to the line's start");
}

#[rstest]
fn given_no_change_when_dot_arrives_then_nothing_happens() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('.')),
        Outcome::Ignored,
        "there is no change to repeat yet"
    );
    assert_eq!(buffer.text(), "one two");
}

#[rstest]
fn given_a_change_when_dot_arrives_then_the_change_repeats() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('c'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    keys(&mut vim, &mut buffer, "X");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), "X two three");
    assert_eq!(vim.mode(), Mode::Normal, "the change left insert mode");

    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('.')),
        Outcome::Handled,
        "dot repeated the change"
    );
    assert_eq!(buffer.text(), "X X three");
    assert_eq!(vim.mode(), Mode::Normal, "the replay left insert mode too");
}

#[rstest]
fn given_a_line_kill_when_dot_arrives_then_another_line_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("first\nsecond\nthird");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('d'));
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(buffer.text(), "second\nthird");
    press(&mut vim, &mut buffer, Key::ch('.'));
    assert_eq!(buffer.text(), "third");
}

#[rstest]
fn given_a_change_when_a_motion_then_dot_arrives_then_the_change_repeats() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('x'));
    assert_eq!(buffer.text(), "ne two three");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 3, "the motion moved to the next word");
    press(&mut vim, &mut buffer, Key::ch('.'));
    assert_eq!(buffer.text(), "ne wo three", "dot did the same kill again");
}

#[rstest]
fn given_a_change_when_dot_repeats_twice_then_dot_is_not_a_new_change() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("aa bb cc dd");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('c'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    keys(&mut vim, &mut buffer, "X");
    press(&mut vim, &mut buffer, Key::escape());
    press(&mut vim, &mut buffer, Key::ch('w'));
    press(&mut vim, &mut buffer, Key::ch('.'));
    assert_eq!(buffer.text(), "X X cc dd");
    press(&mut vim, &mut buffer, Key::ch('w'));
    press(&mut vim, &mut buffer, Key::ch('.'));
    assert_eq!(
        buffer.text(),
        "X X X dd",
        "dot still repeated the first change"
    );
}

#[rstest]
fn given_a_counted_change_when_dot_has_a_count_then_the_new_count_wins() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three four five");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    for key in ['2', 'd', 'w'] {
        press(&mut vim, &mut buffer, Key::ch(key));
    }
    assert_eq!(buffer.text(), "three four five");
    press(&mut vim, &mut buffer, Key::ch('2'));
    press(&mut vim, &mut buffer, Key::ch('.'));
    assert_eq!(
        buffer.text(),
        "five",
        "the two overrode the change's own two"
    );
}

#[rstest]
fn given_a_change_being_recorded_when_dot_replays_then_the_replayed_keys_are_not_recorded() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("abc def");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('q'));
    press(&mut vim, &mut buffer, Key::ch('a'));
    press(&mut vim, &mut buffer, Key::ch('x'));
    press(&mut vim, &mut buffer, Key::ch('.'));
    press(&mut vim, &mut buffer, Key::ch('q'));
    assert_eq!(
        vim.registers().get(&'a').and_then(Register::keys),
        Some(&[Key::ch('x'), Key::ch('.')][..]),
        "the macro holds the dot key, not the change dot replayed"
    );
}

#[rstest]
fn given_normal_mode_when_slash_arrives_then_a_forward_query_begins() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('/')),
        Outcome::Handled,
        "slash begins a query"
    );
    let query = vim.query().expect("a query is now live");
    assert_eq!(query.prompt(), "/");
    assert!(!query.backward());
    assert!(query.is_empty());
}

#[rstest]
fn given_a_typed_query_when_characters_arrive_then_the_caret_finds_each_match() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two one");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    press(&mut vim, &mut buffer, Key::ch('o'));
    press(&mut vim, &mut buffer, Key::ch('n'));
    press(&mut vim, &mut buffer, Key::ch('e'));
    assert_eq!(buffer.caret(), 0, "the first match is at the start");
    assert_eq!(
        buffer.selection(),
        Some((0, 3)),
        "the match is marked so the host can draw it"
    );
    assert_eq!(vim.query().unwrap().text(), "one");
    press(&mut vim, &mut buffer, Key::ch('x'));
    assert_eq!(
        vim.query().unwrap().text(),
        "onex",
        "letters are query text"
    );
    assert_eq!(
        buffer.text(),
        "one two one",
        "the query never writes to the buffer"
    );
}

#[rstest]
fn given_a_query_when_backspace_arrives_then_the_last_letter_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "one");
    press(&mut vim, &mut buffer, Key::new(Code::Backspace));
    assert_eq!(vim.query().unwrap().text(), "on");
}

#[rstest]
fn given_a_query_when_enter_arrives_then_it_is_confirmed_without_handing_the_form_in() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "two");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::enter()),
        Outcome::Handled,
        "enter confirms the query, not the draft"
    );
    assert!(vim.query().is_none(), "the query is over");
    assert_eq!(buffer.selection(), None, "the match highlight is lifted");
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_a_query_when_escape_arrives_then_the_caret_goes_back_where_it_was() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "two");
    assert_eq!(buffer.caret(), 4);
    press(&mut vim, &mut buffer, Key::escape());
    assert!(vim.query().is_none());
    assert_eq!(
        buffer.caret(),
        0,
        "a cancelled query leaves the caret alone"
    );
    assert_eq!(
        buffer.text(),
        "one two",
        "a query never writes to the buffer"
    );
}

#[rstest]
fn given_a_question_mark_when_letters_arrive_then_the_query_searches_backward() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two one");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(10);
    press(&mut vim, &mut buffer, Key::ch('?'));
    keys(&mut vim, &mut buffer, "one");
    let query = vim.query().unwrap();
    assert_eq!(query.prompt(), "?");
    assert!(query.backward());
    assert_eq!(buffer.caret(), 8, "the previous match is behind the caret");
}

#[rstest]
fn given_a_confirmed_query_when_n_arrives_then_the_next_match_is_found() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two one three one");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "one");
    press(&mut vim, &mut buffer, Key::enter());
    press(&mut vim, &mut buffer, Key::ch('n'));
    assert_eq!(buffer.caret(), 8, "n repeats the last query forward");
    press(&mut vim, &mut buffer, Key::ch('N'));
    assert_eq!(buffer.caret(), 0, "N goes back the other way");
}

#[rstest]
fn given_the_caret_inside_a_word_when_ciw_arrives_then_the_whole_word_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5); // inside "two"
    keys(&mut vim, &mut buffer, "ciw");
    assert_eq!(
        buffer.text(),
        "one  three",
        "iw takes the whole word, not just the tail"
    );
    assert_eq!(vim.mode(), Mode::Insert, "c still opens insert");
    assert_eq!(register(&vim, '"'), Some("two"));
}

#[rstest]
fn given_a_word_when_diw_arrives_then_the_surrounding_space_stays() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5);
    keys(&mut vim, &mut buffer, "diw");
    assert_eq!(buffer.text(), "one  three", "iw leaves the blanks alone");
}

#[rstest]
fn given_a_word_when_daw_arrives_then_the_trailing_space_goes_too() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5);
    keys(&mut vim, &mut buffer, "daw");
    assert_eq!(
        buffer.text(),
        "one three",
        "aw takes the word and one blank after it"
    );
    assert_eq!(register(&vim, '"'), Some("two "));
}

#[rstest]
fn given_the_last_word_when_daw_arrives_then_the_space_before_it_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5);
    keys(&mut vim, &mut buffer, "daw");
    assert_eq!(
        buffer.text(),
        "one",
        "aw takes the space before a trailing word"
    );
    assert_eq!(register(&vim, '"'), Some(" two"));
}

#[rstest]
fn given_an_incomplete_object_when_i_arrives_then_the_key_is_waiting_for_the_object() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('d'));
    press(&mut vim, &mut buffer, Key::ch('i'));
    assert_eq!(vim.pending(), Some('i'), "i waits for the object key");
    assert_eq!(buffer.text(), "one two", "nothing changed while waiting");
}

#[rstest]
fn given_a_count_before_ciw_when_it_runs_then_that_many_words_go() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two three four");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "d2aw");
    assert_eq!(buffer.text(), "three four", "a count repeats the object");
    assert_eq!(
        register(&vim, '"'),
        Some("two "),
        "the last taken words are kept"
    );
}

#[rstest]
fn given_the_caret_inside_quotes_when_ci_quote_arrives_then_the_quoted_text_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one \"two\" three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(6); // inside "two"
    keys(&mut vim, &mut buffer, "ci\"");
    assert_eq!(buffer.text(), "one \"\" three", "i\" takes the text inside");
    assert_eq!(vim.mode(), Mode::Insert);
    assert_eq!(register(&vim, '"'), Some("two"));
}

#[rstest]
fn given_the_caret_inside_quotes_when_da_quote_arrives_then_the_quotes_go_too() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one \"two\" three");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(6);
    keys(&mut vim, &mut buffer, "da\"");
    assert_eq!(buffer.text(), "one  three", "a\" takes the quotes as well");
    assert_eq!(register(&vim, '"'), Some("\"two\""));
}

#[rstest]
fn given_the_caret_on_a_quote_when_di_quote_arrives_then_the_text_inside_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("\"two\"");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0); // on the opening quote
    keys(&mut vim, &mut buffer, "di\"");
    assert_eq!(
        buffer.text(),
        "\"\"",
        "standing on the quote still finds the pair"
    );
}

#[rstest]
fn given_the_caret_inside_parens_when_ci_paren_arrives_then_the_text_inside_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("call(a, b)");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(7); // inside (a, b)
    keys(&mut vim, &mut buffer, "ci(");
    assert_eq!(
        buffer.text(),
        "call()",
        "i( takes the text inside the parens"
    );
    assert_eq!(register(&vim, '"'), Some("a, b"));
}

#[rstest]
fn given_the_caret_inside_brackets_when_da_bracket_arrives_then_the_brackets_go_too() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("a[one]b");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(3);
    keys(&mut vim, &mut buffer, "da[");
    assert_eq!(buffer.text(), "ab", "a[ takes the brackets as well");
    assert_eq!(register(&vim, '"'), Some("[one]"));
}

#[rstest]
fn given_no_pair_when_da_quote_arrives_then_nothing_changes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "da\"");
    assert_eq!(buffer.text(), "one two", "no quotes means no object");
}

#[rstest]
fn given_the_caret_on_an_open_paren_when_percent_arrives_then_it_jumps_to_the_close() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("call(a, b)");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4); // on '('
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('%')), Outcome::Handled);
    assert_eq!(buffer.caret(), 9, "the caret lands on the closing paren");
}

#[rstest]
fn given_a_jump_to_the_close_when_percent_arrives_again_then_it_comes_back() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("call(a, b)");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('%'));
    assert_eq!(buffer.caret(), 9);
    press(&mut vim, &mut buffer, Key::ch('%'));
    assert_eq!(
        buffer.caret(),
        4,
        "a second jump comes back to the open paren"
    );
}

#[rstest]
fn given_the_caret_on_a_close_bracket_when_percent_arrives_then_it_jumps_to_the_open() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("a[one]b");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5); // on ']'
    press(&mut vim, &mut buffer, Key::ch('%'));
    assert_eq!(
        buffer.caret(),
        1,
        "jumping back lands on the opening bracket"
    );
}

#[rstest]
fn given_the_caret_on_a_quote_when_percent_arrives_then_it_jumps_to_the_other_quote() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("\"two\"");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('%'));
    assert_eq!(buffer.caret(), 4, "quotes pair too");
}

#[rstest]
fn given_the_caret_on_a_brace_when_percent_arrives_then_it_jumps_to_the_other_brace() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("x{y}z");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('%'));
    assert_eq!(buffer.caret(), 3);
}

#[rstest]
fn given_no_pair_under_the_caret_when_percent_arrives_then_nothing_happens() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(2); // on a plain letter
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('%')), Outcome::Ignored);
    assert_eq!(buffer.caret(), 2, "a letter is not a pair");
}

#[rstest]
fn given_two_paragraphs_when_dip_arrives_then_the_inner_paragraph_goes_but_the_blank_stays() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\n\nthree\nfour");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5); // inside "two"
    keys(&mut vim, &mut buffer, "dip");
    assert_eq!(
        buffer.text(),
        "\nthree\nfour",
        "ip takes the lines of the paragraph, not the blank after them"
    );
    assert_eq!(register(&vim, '"'), Some("one\ntwo\n"));
}

#[rstest]
fn given_a_blank_after_the_paragraph_when_dap_arrives_then_the_blank_goes_too() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\n\nthree\nfour");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(1); // in the first paragraph
    keys(&mut vim, &mut buffer, "dap");
    assert_eq!(
        buffer.text(),
        "three\nfour",
        "ap takes the separator as well"
    );
    assert_eq!(register(&vim, '"'), Some("one\ntwo\n\n"));
}

#[rstest]
fn given_the_last_paragraph_when_dap_arrives_then_the_blank_before_it_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\n\nthree\nfour");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(16); // inside "four"
    keys(&mut vim, &mut buffer, "dap");
    assert_eq!(
        buffer.text(),
        "one\ntwo\n",
        "with no blank after, ap takes the one before"
    );
    assert_eq!(register(&vim, '"'), Some("\nthree\nfour"));
}

#[rstest]
fn given_the_caret_on_a_word_when_star_arrives_then_it_finds_the_next_word_and_n_repeats() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(4); // the first "two"
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('*')), Outcome::Handled);
    assert_eq!(buffer.caret(), 12, "star finds the next occurrence");
    assert_eq!(vim.last_query().map(|q| q.text()), Some("\\v\\btwo\\b"));
    press(&mut vim, &mut buffer, Key::ch('n'));
    assert_eq!(buffer.caret(), 4, "n wraps around to the first one");
}

#[rstest]
fn given_the_caret_on_a_word_when_hash_arrives_then_it_searches_backward() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(12); // the second "two"
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('#')), Outcome::Handled);
    assert_eq!(buffer.caret(), 4, "hash finds the occurrence before");
    assert_eq!(vim.last_query().map(|q| q.backward()), Some(true));
}

#[rstest]
fn given_a_line_when_shift_right_arrives_then_it_gains_an_indent() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, ">>");
    assert_eq!(buffer.text(), "    one\ntwo", ">> indents the whole line");
}

#[rstest]
fn given_a_count_before_shift_right_when_it_runs_then_that_many_lines_are_indented() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "2>>");
    assert_eq!(buffer.text(), "    one\n    two\nthree");
}

#[rstest]
fn given_an_indented_line_when_shift_left_arrives_then_one_indent_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("        one\ntwo");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(8);
    keys(&mut vim, &mut buffer, "<<");
    assert_eq!(buffer.text(), "    one\ntwo", "<< takes one indent unit");
}

#[rstest]
fn given_lines_marked_when_shift_right_arrives_then_every_marked_line_is_indented() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('V'));
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('>'));
    assert_eq!(buffer.text(), "    one\n    two\nthree");
    assert_eq!(
        vim.mode(),
        Mode::Normal,
        "a line-wise edit leaves visual mode"
    );
}

#[rstest]
fn given_several_lines_when_colon_line_number_arrives_then_the_caret_goes_to_that_line() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\n\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(9);
    keys(&mut vim, &mut buffer, ":3");
    assert_eq!(press(&mut vim, &mut buffer, Key::enter()), Outcome::Handled);
    assert_eq!(buffer.caret(), 5, "line three starts after the blank line");
}

#[rstest]
fn given_a_line_number_past_the_end_when_enter_arrives_then_the_caret_stays_put() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, ":99");
    assert_eq!(press(&mut vim, &mut buffer, Key::enter()), Outcome::Ignored);
    assert_eq!(buffer.caret(), 2, "an out-of-range line is no jump");
}

#[rstest]
fn given_a_line_jump_when_control_o_arrives_then_the_caret_returns_to_the_origin() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(9);
    keys(&mut vim, &mut buffer, ":2");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.caret(), 4);
    press(&mut vim, &mut buffer, Key::ch('o').ctrl());
    assert_eq!(buffer.caret(), 9, "a line jump is a jump C-o can undo");
}

#[rstest]
fn given_a_line_with_repeats_when_colon_s_substitutes_then_that_line_changes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two one\nthree one");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ":s/one/xxx");
    assert_eq!(press(&mut vim, &mut buffer, Key::enter()), Outcome::Handled);
    assert_eq!(buffer.text(), "one two one\nthree xxx");
}

#[rstest]
fn given_many_lines_when_colon_percent_s_substitutes_then_every_line_changes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two\ntwo one");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ":%s/one/xxx");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "xxx two\ntwo xxx");
}

#[rstest]
fn given_chinese_when_substituting_then_characters_are_matched() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("队列任务队列");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ":s/队列/列队");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "列队任务列队");
}

#[rstest]
fn given_a_substitution_when_escape_arrives_then_the_draft_is_untouched() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5);
    keys(&mut vim, &mut buffer, ":s/one/xxx");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), "one two");
    assert_eq!(buffer.caret(), 5, "escape brings the hand home");
}

#[rstest]
fn given_an_empty_search_when_enter_arrives_then_nothing_is_written() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ":s//xxx");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "one two", "an empty search changes nothing");
}

#[rstest]
fn given_a_substitution_being_typed_when_the_query_is_read_then_the_replacement_is_visible() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ":s/one/xxx");
    let query = vim.query().expect("a substitution is live");
    assert_eq!(query.prompt(), ":s/");
    assert_eq!(query.text(), "one");
    assert_eq!(query.replacement(), Some("xxx"));
}

#[rstest]
fn given_a_character_selection_when_gv_arrives_then_the_same_words_are_marked_again() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.selection(), Some((0, 4)));
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.selection(), None, "escape dropped the mark");
    keys(&mut vim, &mut buffer, "gv");
    assert_eq!(vim.mode(), Mode::Visual, "gv re-enters visual mode");
    assert_eq!(
        buffer.selection(),
        Some((0, 4)),
        "gv brought back the last character selection"
    );
}

#[rstest]
fn given_a_line_selection_when_gv_arrives_then_the_same_lines_are_marked_again() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('V'));
    press(&mut vim, &mut buffer, Key::ch('j'));
    assert_eq!(buffer.selection(), Some((0, 8)));
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "gv");
    assert_eq!(
        vim.mode(),
        Mode::VisualLine,
        "gv remembers whether the selection was line-wise"
    );
    assert_eq!(buffer.selection(), Some((0, 8)));
}

#[rstest]
fn given_a_selection_taken_by_an_operator_when_gv_arrives_then_it_is_marked_again() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    assert_eq!(buffer.selection(), None, "y consumed the selection");
    keys(&mut vim, &mut buffer, "gv");
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!(buffer.selection(), Some((0, 4)));
}

#[rstest]
fn given_no_prior_selection_when_gv_arrives_then_nothing_happens() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(2);
    assert_eq!(keys_result(&mut vim, &mut buffer, "gv"), Outcome::Ignored);
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(buffer.selection(), None);
    assert_eq!(buffer.caret(), 2, "the caret did not move");
}

#[rstest]
fn given_a_selection_drawn_backwards_when_gv_arrives_then_the_anchor_stays_at_the_far_end() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('v'));
    press(&mut vim, &mut buffer, Key::ch('b'));
    assert_eq!(
        buffer.mark(),
        Some(4),
        "the anchor stayed where v was pressed"
    );
    assert_eq!(buffer.caret(), 0, "the caret ran back to the word's start");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "gv");
    assert_eq!(
        buffer.mark(),
        Some(4),
        "gv kept the far end as the anchor, not the near end"
    );
    assert_eq!(buffer.caret(), 0);
    assert_eq!(buffer.selection(), Some((0, 4)));
}

/// Like `keys`, but reports the last key's outcome for stories that care.
fn keys_result(vim: &mut Vim, buffer: &mut Buffer, typed: &str) -> Outcome {
    let mut outcome = Outcome::Ignored;
    for c in typed.chars() {
        outcome = press(vim, buffer, Key::ch(c));
    }
    outcome
}

#[rstest]
fn given_a_word_when_uppercase_motion_arrives_then_it_is_uppercased_without_losing_text() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gUw");
    assert_eq!(buffer.text(), "HELLO world");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_word_when_lowercase_motion_arrives_then_it_is_lowercased() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("HELLO world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "guw");
    assert_eq!(buffer.text(), "hello world");
}

#[rstest]
fn given_a_word_when_toggle_motion_arrives_then_each_case_is_turned_over() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("Hello world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "g~w");
    assert_eq!(buffer.text(), "hELLO world");
}

#[rstest]
fn given_a_line_when_uppercase_line_arrives_then_the_whole_line_is_uppercased() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gUU");
    assert_eq!(buffer.text(), "HELLO WORLD");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_word_when_uppercase_object_arrives_then_the_inner_object_is_uppercased() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(6);
    keys(&mut vim, &mut buffer, "gUiw");
    assert_eq!(buffer.text(), "hello WORLD");
}

#[rstest]
fn given_a_character_selection_when_uppercase_arrives_then_the_marked_words_are_uppercased() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    keys(&mut vim, &mut buffer, "gU");
    assert_eq!(buffer.text(), "ONE two three");
    assert_eq!(vim.mode(), Mode::Normal, "a case change leaves visual mode");
    assert_eq!(buffer.selection(), None);
}

#[rstest]
fn given_a_filled_register_when_a_case_change_runs_then_the_register_is_untouched() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "yy");
    assert_eq!(register(&vim, '"'), Some("one two\n"));
    buffer.set_caret(4);
    keys(&mut vim, &mut buffer, "gUw");
    assert_eq!(
        register(&vim, '"'),
        Some("one two\n"),
        "a case change is not a yank or a kill"
    );
}

#[rstest]
fn given_normal_mode_when_ctrl_v_arrives_then_a_block_mark_begins() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    assert_eq!(vim.mode(), Mode::VisualBlock);
    assert_eq!(buffer.mark(), Some(1));
    assert_eq!(buffer.caret(), 1);
}

#[rstest]
fn given_a_block_when_motions_extend_it_then_the_shape_holds_columns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('l'));
    assert_eq!(
        vim.selection_shape(&buffer),
        SelectionShape::Block {
            first_line: 0,
            last_line: 1,
            first_column: 1,
            last_column: 2,
        }
    );
}

#[rstest]
fn given_a_block_when_d_arrives_then_only_its_columns_go() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(buffer.text(), "oe\nto\nthree");
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(register(&vim, '"'), Some("n\nw"));
}

#[rstest]
fn given_a_block_when_y_arrives_then_the_columns_are_copied_without_removal() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    assert_eq!(buffer.text(), "one\ntwo\nthree");
    assert_eq!(register(&vim, '"'), Some("n\nw"));
    assert_eq!(buffer.selection(), None);
}

#[rstest]
fn given_a_block_when_o_arrives_then_the_active_corner_swaps() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('l'));
    press(&mut vim, &mut buffer, Key::ch('o'));
    assert_eq!(buffer.mark(), Some(6));
    assert_eq!(buffer.caret(), 1);
}

#[rstest]
fn given_a_block_when_i_and_text_arrive_then_each_line_takes_the_text() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('I'));
    keys(&mut vim, &mut buffer, "X");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), "oXne\ntXwo\nthree");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_block_when_a_and_text_arrive_then_each_line_takes_it_after_the_block() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('A'));
    keys(&mut vim, &mut buffer, "X");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), "onXe\ntwXo\nthree");
}

#[rstest]
fn given_a_block_when_escape_then_gv_arrives_then_the_block_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "gv");
    assert_eq!(vim.mode(), Mode::VisualBlock);
    assert_eq!(buffer.mark(), Some(1));
    assert_eq!(buffer.caret(), 5);
}

#[rstest]
fn given_a_block_when_the_case_verb_arrives_then_only_its_columns_turn() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('l'));
    keys(&mut vim, &mut buffer, "gU");
    assert_eq!(buffer.text(), "ONe\nTWo\nthree");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_yanked_block_when_capital_p_arrives_then_its_columns_land_at_the_caret() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    // Paste the two columns starting at the second line's first column.
    buffer.set_caret(4); // 't' of two, column 0
    press(&mut vim, &mut buffer, Key::ch('P'));
    assert_eq!(buffer.text(), "one\notwo\ntthree");
}

#[rstest]
fn given_a_yanked_block_when_p_arrives_then_the_register_still_holds_the_columns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('y'));
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('p'));
    assert_eq!(
        register(&vim, '"'),
        Some("o\nt"),
        "paste does not eat the register"
    );
}

#[rstest]
fn given_an_empty_register_when_p_arrives_then_nothing_happens() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo");
    buffer.set_caret(0);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('p')), Outcome::Ignored);
    assert_eq!(buffer.text(), "one\ntwo");
}

#[rstest]
fn given_two_jumps_when_control_o_and_control_i_arrive_then_the_caret_walks_back_and_forward() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(4);
    keys(&mut vim, &mut buffer, "gg");
    assert_eq!(buffer.caret(), 0);
    press(&mut vim, &mut buffer, Key::ch('G'));
    let end = buffer.caret();
    assert!(end > 0);

    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('o').ctrl()),
        Outcome::Handled
    );
    assert_eq!(buffer.caret(), 0, "C-o returns to where G started");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('o').ctrl()),
        Outcome::Handled
    );
    assert_eq!(buffer.caret(), 4, "a second C-o reaches the older jump");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('i').ctrl()),
        Outcome::Handled
    );
    assert_eq!(buffer.caret(), 0, "C-i walks forward one step");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('i').ctrl()),
        Outcome::Handled
    );
    assert_eq!(buffer.caret(), end, "C-i reaches the newest jump again");
}

#[rstest]
fn given_a_jump_when_two_single_quotes_arrive_then_the_caret_returns_to_the_last_jump() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('G'));
    keys(&mut vim, &mut buffer, "''");
    assert_eq!(
        buffer.caret(),
        4,
        "the last jump's origin is back under the caret"
    );
}

#[rstest]
fn given_a_jump_and_a_back_step_when_a_new_jump_arrives_then_the_forward_branch_is_dropped() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('G'));
    press(&mut vim, &mut buffer, Key::ch('o').ctrl());
    keys(&mut vim, &mut buffer, "gg");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('i').ctrl()),
        Outcome::Ignored,
        "a new jump discards the way forward"
    );
}

#[rstest]
fn given_a_jump_when_tab_arrives_in_normal_mode_then_it_steps_forward() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('G'));
    let end = buffer.caret();
    press(&mut vim, &mut buffer, Key::ch('o').ctrl());
    assert_eq!(buffer.caret(), 0);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::new(Code::Tab)),
        Outcome::Handled
    );
    assert_eq!(buffer.caret(), end, "Tab is C-i where a terminal sends it");
}

#[rstest]
fn given_normal_mode_when_capital_r_arrives_then_replace_mode_begins_and_keys_overwrite() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('R')), Outcome::Handled);
    assert_eq!(vim.mode(), Mode::Replace, "R opened replace mode");
    keys(&mut vim, &mut buffer, "XYZ");
    assert_eq!(
        buffer.text(),
        "XYZ two",
        "keys overwrote instead of inserting"
    );
    assert_eq!(buffer.caret(), 3, "the caret stepped over what it covered");
}

#[rstest]
fn given_replace_mode_when_escape_arrives_then_normal_mode_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('R'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::escape()),
        Outcome::Handled
    );
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_replace_mode_when_backspace_arrives_then_the_caret_steps_back_without_deleting() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('R'));
    keys(&mut vim, &mut buffer, "ab");
    assert_eq!(buffer.caret(), 2);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::new(Code::Backspace)),
        Outcome::Handled
    );
    assert_eq!(buffer.caret(), 1, "backspace stepped back in replace mode");
    assert_eq!(buffer.text(), "abe", "nothing was taken away");
}

#[rstest]
fn given_replace_mode_at_a_line_break_when_a_character_arrives_then_it_is_written_before_the_break()
{
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("ab\ncd");
    buffer.set_caret(2);
    press(&mut vim, &mut buffer, Key::ch('R'));
    keys(&mut vim, &mut buffer, "XY");
    assert_eq!(buffer.text(), "abXY\ncd", "the break was not covered");
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_a_finished_replace_when_dot_arrives_then_the_same_overwrites_repeat() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "RXY");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), "XYe two");
    buffer.set_caret(4);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('.')), Outcome::Handled);
    assert_eq!(buffer.text(), "XYe XYo", "the replace session played back");
}

#[rstest]
fn given_a_confirmed_query_when_a_new_search_recalls_it_then_the_text_comes_back() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha beta alpha");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "alpha");
    press(&mut vim, &mut buffer, Key::new(Code::Enter));
    press(&mut vim, &mut buffer, Key::ch('/'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('p').alt()),
        Outcome::Handled,
        "M-p recalled the last query"
    );
    assert_eq!(vim.query().expect("a query is live").text(), "alpha");
}

#[rstest]
fn given_two_confirmed_queries_when_meta_p_is_pressed_twice_then_both_are_walked() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha beta gamma");
    buffer.set_caret(0);
    for needle in ["alpha", "beta"] {
        press(&mut vim, &mut buffer, Key::ch('/'));
        keys(&mut vim, &mut buffer, needle);
        press(&mut vim, &mut buffer, Key::new(Code::Enter));
    }
    press(&mut vim, &mut buffer, Key::ch('/'));
    press(&mut vim, &mut buffer, Key::ch('p').alt());
    assert_eq!(vim.query().expect("a query is live").text(), "beta");
    press(&mut vim, &mut buffer, Key::ch('p').alt());
    assert_eq!(vim.query().expect("a query is live").text(), "alpha");
}

#[rstest]
fn given_a_recalled_query_when_meta_n_is_pressed_then_the_newer_one_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha beta gamma");
    buffer.set_caret(0);
    for needle in ["alpha", "beta"] {
        press(&mut vim, &mut buffer, Key::ch('/'));
        keys(&mut vim, &mut buffer, needle);
        press(&mut vim, &mut buffer, Key::new(Code::Enter));
    }
    press(&mut vim, &mut buffer, Key::ch('/'));
    press(&mut vim, &mut buffer, Key::ch('p').alt());
    assert_eq!(vim.query().expect("a query is live").text(), "beta");
    press(&mut vim, &mut buffer, Key::ch('n').alt());
    assert_eq!(vim.query().expect("a query is live").text(), "");
}

#[rstest]
fn given_no_query_history_when_meta_p_arrives_then_nothing_is_recalled() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha beta");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('p').alt()),
        Outcome::Ignored,
        "an empty history recalls nothing"
    );
}

#[rstest]
fn given_a_word_when_ys_iw_quote_arrives_then_the_word_is_wrapped() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "ysiw\"");
    assert_eq!(
        buffer.text(),
        "\"hello\" world",
        "the word gained a pair of quotes"
    );
}

#[rstest]
fn given_a_parenthesised_word_when_ds_arrives_then_the_pair_is_removed() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("(hello) world");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "ds(");
    assert_eq!(
        buffer.text(),
        "hello world",
        "the parentheses were taken away"
    );
}

#[rstest]
fn given_a_quoted_word_when_cs_arrives_then_the_pair_is_changed() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("\"hello\" world");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "cs\"'");
    assert_eq!(
        buffer.text(),
        "'hello' world",
        "double quotes became single"
    );
}

#[rstest]
fn given_a_bracketed_word_when_ds_arrives_then_the_brackets_go() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("[hello] world");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "ds]");
    assert_eq!(
        buffer.text(),
        "hello world",
        "either half names the bracket pair"
    );
}

#[rstest]
fn given_a_parenthesised_word_when_cs_arrives_then_the_pair_changes() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("(hello) world");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "cs({");
    assert_eq!(buffer.text(), "{hello} world", "parentheses became braces");
}

#[rstest]
fn given_no_pair_at_the_caret_when_ds_arrives_then_nothing_happens() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "ds(");
    assert_eq!(buffer.text(), "hello world");
}

#[rstest]
fn given_a_word_when_ys_with_an_unknown_delimiter_arrives_then_nothing_is_written() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "ysiw#");
    assert_eq!(buffer.text(), "hello world", "a non-pair writes nothing");
}

#[rstest]
fn given_a_caret_in_a_paragraph_when_brace_right_arrives_then_it_moves_to_the_next_paragraph() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha\n\nbeta\n\ngamma");
    buffer.set_caret(2);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('}')), Outcome::Handled);
    assert_eq!(
        buffer.caret(),
        7,
        "the caret reached the next paragraph's first line"
    );
}

#[rstest]
fn given_a_caret_in_a_later_paragraph_when_brace_left_arrives_then_it_moves_back() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha\n\nbeta\n\ngamma");
    buffer.set_caret(13);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('{')), Outcome::Handled);
    assert_eq!(
        buffer.caret(),
        7,
        "the caret reached the previous paragraph's first line"
    );
}

#[rstest]
fn given_a_count_when_brace_right_arrives_then_it_crosses_that_many_paragraphs() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha\n\nbeta\n\ngamma");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "2");
    press(&mut vim, &mut buffer, Key::ch('}'));
    assert_eq!(buffer.caret(), 13, "two braces were crossed at once");
}

#[rstest]
fn given_a_paragraph_target_when_d_arrives_then_it_takes_to_the_next_paragraph() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("alpha\n\nbeta\ngamma");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "d}");
    assert_eq!(
        buffer.text(),
        "beta\ngamma",
        "the whole first paragraph went"
    );
}

#[rstest]
fn given_a_digit_under_the_caret_when_ctrl_a_arrives_then_the_number_grows() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("count = 41");
    buffer.set_caret(8);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('a').ctrl()),
        Outcome::Handled
    );
    assert_eq!(buffer.text(), "count = 42");
}

#[rstest]
fn given_a_digit_when_ctrl_x_arrives_then_the_number_shrinks() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("count = 41");
    buffer.set_caret(8);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('x').ctrl()),
        Outcome::Handled
    );
    assert_eq!(buffer.text(), "count = 40");
}

#[rstest]
fn given_a_count_when_ctrl_a_arrives_then_it_adds_that_much() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("count = 41");
    buffer.set_caret(8);
    keys(&mut vim, &mut buffer, "3");
    press(&mut vim, &mut buffer, Key::ch('a').ctrl());
    assert_eq!(buffer.text(), "count = 44");
}

#[rstest]
fn given_no_digit_under_the_caret_when_ctrl_a_arrives_then_nothing_changes() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("abc def");
    buffer.set_caret(1);
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('a').ctrl()),
        Outcome::Ignored
    );
    assert_eq!(buffer.text(), "abc def");
}

#[rstest]
fn given_an_incremented_number_when_dot_arrives_then_the_increase_repeats() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("count = 41");
    buffer.set_caret(8);
    press(&mut vim, &mut buffer, Key::ch('a').ctrl());
    press(&mut vim, &mut buffer, Key::ch('.'));
    assert_eq!(buffer.text(), "count = 43", "dot ran the same add again");
}

#[rstest]
fn given_a_long_line_when_gqq_arrives_then_its_words_are_folded_to_the_width() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(12);
    let mut buffer = Buffer::new("one two three four");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gqq");
    assert_eq!(buffer.text(), "one two\nthree four");
    assert_eq!(buffer.caret(), 0, "the caret sits on the first word");
}

#[rstest]
fn given_an_indented_line_when_gqq_arrives_then_every_wrapped_line_keeps_the_indent() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(12);
    let mut buffer = Buffer::new("  one two three");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "gqq");
    assert_eq!(buffer.text(), "  one two\n  three");
    assert_eq!(buffer.caret(), 2, "the caret sits past the indent");
}

#[rstest]
fn given_a_line_that_fits_when_gqq_arrives_then_nothing_is_written() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(40);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    assert_eq!(press(&mut vim, &mut buffer, Key::ch('g')), Outcome::Handled);
    press(&mut vim, &mut buffer, Key::ch('q'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('q')),
        Outcome::Handled,
        "gqq still answers, but writes nothing"
    );
    assert_eq!(buffer.text(), "one two three");
    buffer.undo();
    assert_eq!(buffer.text(), "one two three", "no undo step was added");
}

#[rstest]
fn given_wide_characters_when_gqq_arrives_then_each_counts_as_two_columns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(8);
    let mut buffer = Buffer::new("中文 测试");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gqq");
    // Each pair is four columns; with a separator they cannot share a line.
    assert_eq!(buffer.text(), "中文\n测试");
}

#[rstest]
fn given_a_paragraph_over_several_lines_when_gqip_arrives_then_it_is_one_reflowed_span() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(7);
    let mut buffer = Buffer::new("aaa bbb ccc\nddd eee fff");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gqip");
    assert_eq!(buffer.text(), "aaa bbb\nccc ddd\neee fff");
}

#[rstest]
fn given_a_reflowed_line_when_undo_arrives_then_the_original_line_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(8);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gqq");
    assert_eq!(buffer.text(), "one two\nthree");
    buffer.undo();
    assert_eq!(
        buffer.text(),
        "one two three",
        "one undo step folded the line back"
    );
}

#[rstest]
fn given_marked_lines_when_gq_arrives_then_the_selection_is_reflowed() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(8);
    let mut buffer = Buffer::new("head\none two three\ntail");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('j'));
    press(&mut vim, &mut buffer, Key::ch('V'));
    press(&mut vim, &mut buffer, Key::ch('g'));
    press(&mut vim, &mut buffer, Key::ch('q'));
    press(&mut vim, &mut buffer, Key::ch('q'));
    assert_eq!(buffer.text(), "head\none two\nthree\ntail");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_motion_when_gq_takes_it_then_the_words_it_covers_are_folded() {
    let mut vim = Vim::starting_in(Mode::Normal);
    vim.set_width(6);
    let mut buffer = Buffer::new("one two three rest");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gqw");
    // `w` lands on "two", so only the first word span is reflowed: no change.
    assert_eq!(buffer.text(), "one two three rest");
}

#[rstest]
fn given_a_draft_being_typed_when_the_caret_shape_is_read_then_it_is_a_bar() {
    let vim = Vim::typing();
    assert_eq!(vim.mode(), Mode::Insert);
    assert_eq!(vim.cursor_shape(), CursorShape::Bar);
}

#[rstest]
fn given_normal_mode_when_the_caret_shape_is_read_then_it_covers_a_character() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("word");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(vim.cursor_shape(), CursorShape::Block);
}

#[rstest]
fn given_replace_mode_when_the_caret_shape_is_read_then_it_underlines_a_character() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("word");
    press(&mut vim, &mut buffer, Key::ch('R'));
    assert_eq!(vim.mode(), Mode::Replace);
    assert_eq!(vim.cursor_shape(), CursorShape::Underline);
}

#[rstest]
fn given_each_mark_when_the_caret_shape_is_read_then_it_covers_a_character() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two\nthree");
    for key in ['v', 'V'] {
        press(&mut vim, &mut buffer, Key::ch(key));
        assert_eq!(
            vim.cursor_shape(),
            CursorShape::Block,
            "{key} did not cover a character"
        );
        press(&mut vim, &mut buffer, Key::escape());
    }
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    assert_eq!(vim.mode(), Mode::VisualBlock);
    assert_eq!(vim.cursor_shape(), CursorShape::Block);
}

#[rstest]
fn given_a_mode_change_when_the_caret_shape_is_read_then_it_follows_the_mode() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("word");
    assert_eq!(vim.cursor_shape(), CursorShape::Block);
    press(&mut vim, &mut buffer, Key::ch('i'));
    assert_eq!(vim.cursor_shape(), CursorShape::Bar);
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(vim.cursor_shape(), CursorShape::Block);
}

#[rstest]
fn given_a_fresh_editor_when_the_default_is_built_then_it_starts_in_normal_mode() {
    let vim = Vim::default();
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(vim.cursor_shape(), CursorShape::Block);
}

#[rstest]
fn given_a_line_when_l_walks_to_the_end_then_the_caret_stays_on_the_last_character() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    buffer.set_caret(2);
    press(&mut vim, &mut buffer, Key::ch('l'));
    assert_eq!(
        buffer.caret(),
        2,
        "l left the block past the last character"
    );
}

#[rstest]
fn given_a_line_when_dollar_arrives_then_the_caret_sits_on_the_last_character() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::ch('$'));
    assert_eq!(buffer.caret(), 6, "$ did not stop on the last character");
}

#[rstest]
fn given_a_short_line_below_when_j_arrives_then_the_caret_stays_on_its_last_character() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("abcdef\nx");
    buffer.set_caret(5);
    press(&mut vim, &mut buffer, Key::ch('j'));
    assert_eq!(
        buffer.caret(),
        7,
        "j left the block past the short line's only character"
    );
}

#[rstest]
fn given_an_empty_line_when_dollar_arrives_then_the_caret_stays_on_the_break() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\n\ntwo");
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('$'));
    assert_eq!(
        buffer.caret(),
        4,
        "the empty line has no character to cover"
    );
}

#[rstest]
fn given_insert_mode_when_right_walks_past_the_end_then_the_bar_stands_after_the_last_character() {
    let mut vim = Vim::default();
    let mut buffer = Buffer::new("one");
    press(&mut vim, &mut buffer, Key::ch('i'));
    buffer.set_caret(2);
    press(&mut vim, &mut buffer, Key::new(Code::Right));
    assert_eq!(buffer.caret(), 3, "the bar was held back like a block");
}

#[rstest]
fn given_insert_mode_at_the_end_when_escape_arrives_then_the_block_pulls_back() {
    let mut vim = Vim::default();
    let mut buffer = Buffer::new("one");
    press(&mut vim, &mut buffer, Key::ch('i'));
    buffer.set_caret(3);
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(
        buffer.caret(),
        2,
        "the block was left past the last character"
    );
}

#[rstest]
fn given_a_v_prefix_in_a_search_when_letters_arrive_then_the_pattern_matches() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("call foo9 and foo12");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, r"\vfoo[0-9]+");
    assert_eq!(
        buffer.caret(),
        5,
        "the pattern's first match moved the caret"
    );
    assert_eq!(buffer.mark(), Some(9), "the whole match is marked");
    let query = vim.query().expect("a query is live");
    assert_eq!(
        query.text(),
        r"\vfoo[0-9]+",
        "the prefix stays visible in the prompt"
    );
}

#[rstest]
fn given_a_search_without_the_prefix_when_metacharacters_arrive_then_they_are_literal() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("a.c axc");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "a.c");
    assert_eq!(buffer.caret(), 0, "a dot without the prefix matches a dot");
    assert_eq!(buffer.mark(), Some(3), "only the literal three characters");
}

#[rstest]
fn given_a_confirmed_pattern_when_n_arrives_then_it_repeats_as_a_pattern() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("foo1 foo22 foo333");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, r"\vfoo[0-9]+");
    press(&mut vim, &mut buffer, Key::enter());
    press(&mut vim, &mut buffer, Key::ch('n'));
    assert_eq!(buffer.caret(), 5, "n found the second match");
    assert_eq!(
        vim.last_query().map(|q| q.text()),
        Some(r"\vfoo[0-9]+"),
        "n kept the pattern"
    );
}

#[rstest]
fn given_an_unsupported_pattern_when_it_is_typed_then_the_caret_does_not_move() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, r"\v\d");
    assert_eq!(buffer.caret(), 0, "a refused pattern moves nothing");
    assert_eq!(buffer.mark(), None, "and leaves no match marked");
}

#[rstest]
fn given_a_pattern_substitution_when_enter_arrives_then_every_match_is_written() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("a1 b22 c333");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, ":");
    keys(&mut vim, &mut buffer, "%s/");
    keys(&mut vim, &mut buffer, r"\v[0-9]+");
    press(&mut vim, &mut buffer, Key::ch('/'));
    keys(&mut vim, &mut buffer, "#");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "a# b# c#", "the pattern replaced every run");
}

#[rstest]
fn given_words_fed_from_outside_when_capital_p_arrives_then_the_words_land_in_the_draft() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    vim.feed_words("hello ", false);
    press(&mut vim, &mut buffer, Key::ch('P'));
    assert_eq!(buffer.text(), "hello one two");
}

#[rstest]
fn given_linewise_words_fed_from_outside_when_p_arrives_then_a_new_line_opens_below() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo");
    buffer.set_caret(0);
    vim.feed_words("zero", true);
    press(&mut vim, &mut buffer, Key::ch('p'));
    assert_eq!(buffer.text(), "one\nzero\ntwo");
}

#[rstest]
fn given_words_fed_from_outside_when_p_arrives_then_the_register_keeps_them() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one");
    vim.feed_words("hello", false);
    press(&mut vim, &mut buffer, Key::ch('p'));
    assert_eq!(register(&vim, '"'), Some("hello"));
}

#[rstest]
#[case("2W", 0, 10)]
#[case("B", 8, 6)]
#[case("2E", 0, 8)]
fn given_punctuation_when_moving_by_big_words_then_only_blanks_separate_them(
    #[case] motion: &str,
    #[case] start: usize,
    #[case] target: usize,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("ab.cd ef! gh ij kl");
    buffer.set_caret(start);
    keys(&mut vim, &mut buffer, motion);
    assert_eq!(buffer.caret(), target);
}

#[rstest]
#[case("2d2W", "kl", "ab.cd ef! gh ij ", Mode::Normal)]
#[case("c2W", " gh ij kl", "ab.cd ef!", Mode::Insert)]
#[case("dE", " ef! gh ij kl", "ab.cd", Mode::Normal)]
#[case("y2aW", "ab.cd ef! gh ij kl", "ab.cd ef! ", Mode::Normal)]
fn given_big_words_when_an_operator_takes_them_then_one_span_reaches_the_register(
    #[case] action: &str,
    #[case] left: &str,
    #[case] taken: &str,
    #[case] mode: Mode,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("ab.cd ef! gh ij kl");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, action);
    assert_eq!(buffer.text(), left);
    assert_eq!(register(&vim, '"'), Some(taken));
    assert_eq!(vim.mode(), mode);
}

#[rstest]
#[case("d0", "cd ef!")]
#[case("2dh", "acd ef!")]
#[case("d2l", "ab. ef!")]
fn given_a_midline_caret_when_deleting_horizontally_then_only_the_crossed_text_goes(
    #[case] action: &str,
    #[case] left: &str,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("ab.cd ef!");
    buffer.set_caret(3);
    keys(&mut vim, &mut buffer, action);
    assert_eq!(buffer.text(), left);
}

#[rstest]
#[case("iw", 3, 5)]
#[case("iW", 1, 7)]
#[case("aW", 1, 8)]
#[case("i)", 3, 5)]
#[case("a(", 2, 6)]
fn given_a_character_mark_when_an_object_arrives_then_it_is_selected(
    #[case] object: &str,
    #[case] from: usize,
    #[case] to: usize,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new(" a(bc)! next");
    buffer.set_caret(4);
    keys(&mut vim, &mut buffer, "v");
    keys(&mut vim, &mut buffer, object);
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!(buffer.selection(), Some((from, to)));
}

#[rstest]
#[case("U", "AB.CD ef!")]
#[case("u", "ab.cd ef!")]
#[case("~", "Ab.CD ef!")]
#[case("x", " ef!")]
fn given_a_selected_big_word_when_edited_then_the_rest_stays_put(
    #[case] action: &str,
    #[case] left: &str,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("aB.cd ef!");
    buffer.set_caret(2);
    keys(&mut vim, &mut buffer, "viW");
    keys(&mut vim, &mut buffer, action);
    assert_eq!(buffer.text(), left);
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
#[case("yaW", 3, "  c.d")]
#[case("yaW", 10, "  e.f")]
#[case("y2iW", 0, "a.b  ")]
#[case("yW", 10, "e.f")]
#[case("vEy", 0, "a.b")]
#[case("v2aWy", 0, "a.b  c.d  ")]
fn given_spaced_words_when_yanked_then_the_register_respects_word_boundaries(
    #[case] action: &str,
    #[case] start: usize,
    #[case] expected: &str,
) {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a.b  c.d  e.f\nnext");
    buffer.set_caret(start);
    keys(&mut vim, &mut buffer, action);
    assert_eq!(register(&vim, '"'), Some(expected));
}

#[rstest]
fn given_a_named_register_when_a_counted_yank_arrives_then_it_keeps_both_words() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a.b  c.d  e.f");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "\"a2yW");
    assert_eq!(register(&vim, 'a'), Some("a.b  c.d  "));
}

#[rstest]
fn given_a_cancelled_counted_operator_when_w_arrives_then_it_moves_one_word() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a.b  c.d  e.f");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "2d3");
    press(&mut vim, &mut buffer, Key::escape());
    keys(&mut vim, &mut buffer, "W");
    assert_eq!(buffer.caret(), 5);
}

#[rstest]
fn given_a_typed_insert_session_when_undo_arrives_then_the_whole_session_returns() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("ab");
    keys(&mut vim, &mut buffer, "xyz");
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), "abxyz");
    buffer.undo();
    assert_eq!(buffer.text(), "ab", "one undo must take the session back");
    assert_eq!(buffer.caret(), 2);
}

#[rstest]
fn given_a_block_insert_session_when_undo_arrives_then_every_row_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    keys(&mut vim, &mut buffer, "I>");
    press(&mut vim, &mut buffer, Key::ch('x'));
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(buffer.text(), ">xone\n>xtwo");
    buffer.undo();
    assert_eq!(buffer.text(), "one\ntwo", "the block session is one step");
}

#[rstest]
fn given_a_whole_draft_substitution_when_undo_arrives_then_every_match_returns() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two one");
    keys(&mut vim, &mut buffer, ":%s/one/ONE");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "ONE two ONE");
    buffer.undo();
    assert_eq!(buffer.text(), "one two one");
}

#[rstest]
fn given_words_before_the_caret_when_insert_control_w_arrives_then_the_word_goes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one two   ");
    press(&mut vim, &mut buffer, Key::ch('w').ctrl());
    assert_eq!(buffer.text(), "one ");
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_words_before_the_caret_when_insert_control_u_arrives_then_the_line_start_remains() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("abc def");
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('u').ctrl());
    assert_eq!(buffer.text(), "def");
    assert_eq!(buffer.caret(), 0);
}

#[rstest]
fn given_a_line_when_insert_control_t_and_d_arrive_then_it_indents_and_outdents() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("one");
    buffer.set_caret(2);
    press(&mut vim, &mut buffer, Key::ch('t').ctrl());
    assert_eq!(buffer.text(), "    one");
    assert_eq!(buffer.caret(), 6);
    press(&mut vim, &mut buffer, Key::ch('d').ctrl());
    assert_eq!(buffer.text(), "one");
    assert_eq!(buffer.caret(), 2);
}

#[rstest]
fn given_a_named_register_when_insert_control_r_arrives_then_its_words_go_in() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("hello world");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "\"ayw");
    buffer.set_caret(11);
    press(&mut vim, &mut buffer, Key::ch('i'));
    press(&mut vim, &mut buffer, Key::ch('r').ctrl());
    press(&mut vim, &mut buffer, Key::ch('a'));
    assert_eq!(buffer.text(), "hello worldhello ");
    assert_eq!(vim.mode(), Mode::Insert);
}

#[rstest]
fn given_insert_mode_when_control_o_and_a_normal_verb_arrive_then_writing_resumes() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("ab");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('o').ctrl());
    assert_eq!(vim.mode(), Mode::Normal);
    press(&mut vim, &mut buffer, Key::ch('x'));
    assert_eq!(buffer.text(), "a");
    assert_eq!(vim.mode(), Mode::Insert, "C-o runs one normal command");
    keys(&mut vim, &mut buffer, "Z");
    assert_eq!(buffer.text(), "aZ");
}

#[rstest]
fn given_a_half_typed_operator_when_escape_arrives_then_the_host_is_not_cancelled() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('d'));
    assert_eq!(vim.pending(), Some('d'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::escape()),
        Outcome::Handled
    );
    assert_eq!(vim.pending(), None);
    assert_eq!(buffer.text(), "one two");
}

#[rstest]
fn given_a_visual_mark_when_escape_arrives_then_the_mode_is_normal_not_a_host_cancel() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v'));
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(
        press(&mut vim, &mut buffer, Key::escape()),
        Outcome::Handled
    );
    assert_eq!(vim.mode(), Mode::Normal);
    assert_eq!(buffer.selection(), None);
    keys(&mut vim, &mut buffer, "gv");
    assert_eq!(vim.mode(), Mode::Visual, "gv still remembers the mark");
}

#[rstest]
fn given_a_typed_ex_line_when_it_is_still_being_typed_then_the_host_can_draw_it() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    press(&mut vim, &mut buffer, Key::ch(':'));
    assert_eq!(vim.ex_input().as_deref(), Some(":"));
    press(&mut vim, &mut buffer, Key::ch('2'));
    assert_eq!(vim.ex_input().as_deref(), Some(":2"));
    press(&mut vim, &mut buffer, Key::ch('3'));
    press(&mut vim, &mut buffer, Key::new(Code::Backspace));
    assert_eq!(vim.ex_input().as_deref(), Some(":2"));
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.caret(), 4, "line two starts at the fifth character");
    press(&mut vim, &mut buffer, Key::ch(':'));
    press(&mut vim, &mut buffer, Key::escape());
    assert_eq!(vim.ex_input(), None);
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_live_query_when_the_draft_has_matches_then_the_host_can_draw_them_all() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two one");
    keys(&mut vim, &mut buffer, "/one");
    assert_eq!(vim.query_matches(&buffer), vec![(0, 3), (8, 11)]);
    assert_eq!(vim.query_error(), None);
    press(&mut vim, &mut buffer, Key::escape());
}

#[rstest]
fn given_a_refused_pattern_when_the_query_is_live_then_the_host_gets_the_reason() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    keys(&mut vim, &mut buffer, "/\\v(");
    assert!(vim.query_error().is_some());
    assert!(vim.query_matches(&buffer).is_empty());
}

#[rstest]
fn given_a_case_flag_when_colon_s_runs_then_matches_fold_case() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("One one ONE");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":s/one/x/i");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "x x x");
}

#[rstest]
fn given_a_confirm_flag_when_each_match_is_answered_then_only_the_yes_ones_change() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one one");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":s/one/x/c");
    press(&mut vim, &mut buffer, Key::enter());
    assert!(vim.ex_input().unwrap_or_default().contains("replace?"));
    press(&mut vim, &mut buffer, Key::ch('y'));
    assert_eq!(buffer.text(), "x one");
    press(&mut vim, &mut buffer, Key::ch('n'));
    assert_eq!(buffer.text(), "x one");
    assert_eq!(vim.ex_input(), None);
}

#[rstest]
fn given_a_line_range_when_colon_s_runs_then_only_those_lines_change() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\none\none");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":2,3s/one/x");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "one\nx\nx");
}

#[rstest]
fn given_a_finished_substitute_when_ampersand_arrives_then_that_line_and_the_draft_repeat() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one one\ntwo one");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":s/one/x");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "x x\ntwo one");
    buffer.set_caret(8);
    press(&mut vim, &mut buffer, Key::ch('&'));
    assert_eq!(buffer.text(), "x x\ntwo x");
    buffer.set_caret(0);
    buffer.insert("one ");
    keys(&mut vim, &mut buffer, "g&");
    assert_eq!(buffer.text(), "x x x\ntwo x");
}

#[rstest]
fn given_a_typed_ex_line_when_up_is_pressed_then_the_history_comes_back() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":2");
    press(&mut vim, &mut buffer, Key::enter());
    press(&mut vim, &mut buffer, Key::ch(':'));
    press(&mut vim, &mut buffer, Key::new(Code::Up));
    assert_eq!(vim.ex_input().as_deref(), Some(":2"));
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_sentences_when_the_sentence_keys_arrive_then_moves_and_objects_follow_them() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("One. Two! Three?");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ")");
    assert_eq!(buffer.caret(), 5, "the next sentence starts after the stop");
    keys(&mut vim, &mut buffer, "(");
    assert_eq!(buffer.caret(), 0);
    buffer.set_caret(5);
    keys(&mut vim, &mut buffer, "das");
    assert_eq!(buffer.text(), "One. Three?");
}

#[rstest]
fn given_a_word_and_a_longer_word_when_star_and_g_star_arrive_then_the_edges_differ() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("cat scatter cat");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('*'));
    assert_eq!(buffer.caret(), 12, "star wants a whole word");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "g*");
    assert_eq!(buffer.caret(), 5, "g* matches inside a longer word");
    buffer.set_caret(12);
    keys(&mut vim, &mut buffer, "g#");
    assert_eq!(buffer.caret(), 5, "g# walks back without word edges");
}

#[rstest]
fn given_a_last_search_when_gn_or_dgn_arrives_then_the_next_match_is_marked_or_taken() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two one");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "/one");
    press(&mut vim, &mut buffer, Key::enter());
    keys(&mut vim, &mut buffer, "gn");
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!(buffer.selection(), Some((0, 3)));
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "dgn");
    assert_eq!(buffer.text(), " two one");
}

#[rstest]
fn given_a_word_prefix_when_insert_control_n_and_p_arrive_then_the_draft_words_cycle() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("alpha alphabet ");
    keys(&mut vim, &mut buffer, "alp");
    press(&mut vim, &mut buffer, Key::ch('n').ctrl());
    assert_eq!(buffer.text(), "alpha alphabet alpha");
    press(&mut vim, &mut buffer, Key::ch('n').ctrl());
    assert_eq!(buffer.text(), "alpha alphabet alphabet");
    press(&mut vim, &mut buffer, Key::ch('p').ctrl());
    assert_eq!(buffer.text(), "alpha alphabet alpha");
}

#[rstest]
fn given_a_hex_number_when_control_a_arrives_then_it_steps_in_hex() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("0x0f");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('a').ctrl());
    assert_eq!(buffer.text(), "0x10");
    press(&mut vim, &mut buffer, Key::ch('x').ctrl());
    assert_eq!(buffer.text(), "0x0f");
}

#[rstest]
fn given_a_confirmed_search_when_it_is_not_cleared_then_its_matches_stay_for_the_host() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two one");
    keys(&mut vim, &mut buffer, "/one");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(vim.search_matches(&buffer), vec![(0, 3), (8, 11)]);
    keys(&mut vim, &mut buffer, ":noh");
    press(&mut vim, &mut buffer, Key::enter());
    assert!(vim.search_matches(&buffer).is_empty());
    keys(&mut vim, &mut buffer, "/one");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(vim.search_matches(&buffer), vec![(0, 3), (8, 11)]);
}

#[rstest]
fn given_a_column_on_a_long_line_when_j_passes_a_short_line_then_the_column_is_kept() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("abcdef\nab\nabcdef");
    buffer.set_caret(4);
    press(&mut vim, &mut buffer, Key::ch('j'));
    assert_eq!(buffer.caret(), 8, "the short line clamps the caret");
    press(&mut vim, &mut buffer, Key::ch('j'));
    assert_eq!(buffer.caret(), 14, "the desired column comes back");
    press(&mut vim, &mut buffer, Key::ch('g'));
    press(&mut vim, &mut buffer, Key::ch('k'));
    assert_eq!(buffer.caret(), 8);
}

#[rstest]
fn given_a_block_mark_when_shift_right_arrives_then_every_line_is_indented() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("ab\ncd");
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('v').ctrl());
    press(&mut vim, &mut buffer, Key::ch('j'));
    keys(&mut vim, &mut buffer, ">");
    assert_eq!(buffer.text(), "    ab\n    cd");
    assert_eq!(vim.mode(), Mode::Normal);
}

#[rstest]
fn given_a_line_below_when_insert_control_e_arrives_then_its_column_character_lands() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("abc\ndef");
    buffer.set_caret(1);
    press(&mut vim, &mut buffer, Key::ch('e').ctrl());
    assert_eq!(buffer.text(), "aebc\ndef");
    buffer.set_caret(6);
    press(&mut vim, &mut buffer, Key::ch('y').ctrl());
    assert_eq!(buffer.text(), "aebc\ndeef");
}

#[rstest]
fn given_two_deletes_when_numbered_registers_are_read_then_the_history_is_kept() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "dw");
    keys(&mut vim, &mut buffer, "dw");
    assert_eq!(register(&vim, '1'), Some("two "));
    assert_eq!(register(&vim, '2'), Some("one "));
    keys(&mut vim, &mut buffer, "\"2P");
    assert_eq!(buffer.text(), "one three");
}

#[rstest]
fn given_completion_candidates_when_the_host_asks_then_the_current_list_is_said() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("alpha alphabet ");
    keys(&mut vim, &mut buffer, "alp");
    press(&mut vim, &mut buffer, Key::ch('n').ctrl());
    let said = vim.completion_says().unwrap_or_default();
    assert!(said.contains("alpha") && said.contains("alphabet") && said.contains("(1/2)"));
}

#[rstest]
fn given_the_help_when_it_is_read_in_chinese_then_every_row_has_a_translation() {
    let en = pearl_vim::help();
    let zh = pearl_vim::help_zh();
    assert_eq!(en.len(), zh.len());
    for ((en_key, _), (zh_key, zh_text)) in en.iter().zip(zh.iter()) {
        assert_eq!(en_key, zh_key);
        assert!(
            zh_text
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        );
    }
}

#[rstest]
fn given_a_wrapped_line_when_gj_and_gk_arrive_then_the_caret_moves_by_display_rows() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("abcdefgh\nxy");
    vim.set_width(4);
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gj");
    assert_eq!(buffer.caret(), 4, "gj moves to the next wrapped row");
    keys(&mut vim, &mut buffer, "gj");
    assert_eq!(buffer.caret(), 9, "the next row starts the following line");
    keys(&mut vim, &mut buffer, "gk");
    assert_eq!(buffer.caret(), 4);
}

#[rstest]
fn given_a_finished_insert_when_control_a_arrives_then_the_typed_text_returns() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("");
    keys(&mut vim, &mut buffer, "ab");
    press(&mut vim, &mut buffer, Key::escape());
    press(&mut vim, &mut buffer, Key::ch('a'));
    press(&mut vim, &mut buffer, Key::ch('a').ctrl());
    assert_eq!(buffer.text(), "abab");
}

#[rstest]
fn given_a_cached_search_when_the_draft_changes_then_the_matches_are_recomputed() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two one");
    keys(&mut vim, &mut buffer, "/one");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(vim.search_matches(&buffer).len(), 2);
    buffer.insert("one ");
    assert_eq!(vim.search_matches(&buffer).len(), 3);
}

#[rstest]
fn given_a_character_mark_when_o_arrives_then_the_two_ends_swap() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "v");
    keys(&mut vim, &mut buffer, "l");
    keys(&mut vim, &mut buffer, "o");
    assert_eq!(buffer.mark(), Some(1));
    assert_eq!(buffer.caret(), 0);
    assert_eq!(vim.mode(), Mode::Visual);
}

#[rstest]
fn given_two_changes_when_g_semicolon_and_g_comma_arrive_then_the_change_list_walks() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two three");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "x");
    buffer.set_caret(buffer.len_chars() - 1);
    keys(&mut vim, &mut buffer, "x");
    keys(&mut vim, &mut buffer, "g;");
    assert_eq!(buffer.caret(), 10, "the newest change comes first");
    keys(&mut vim, &mut buffer, "g;");
    assert_eq!(buffer.caret(), 0, "g; walks to the older change");
    keys(&mut vim, &mut buffer, "g,");
    assert_eq!(buffer.caret(), 10, "g, walks forward again");
}

#[rstest]
fn given_a_finished_insert_when_gi_arrives_then_writing_resumes_where_it_stopped() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("");
    keys(&mut vim, &mut buffer, "ab");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "gi");
    assert_eq!(vim.mode(), Mode::Insert);
    assert_eq!(buffer.caret(), 2);
    keys(&mut vim, &mut buffer, "c");
    assert_eq!(buffer.text(), "abc");
}

#[rstest]
fn given_a_last_ex_command_when_at_colon_arrives_then_it_runs_again() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one two\none three");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":s/one/x");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "x two\none three");
    buffer.set_caret(8);
    keys(&mut vim, &mut buffer, "@:");
    assert_eq!(buffer.text(), "x two\nx three");
}

#[rstest]
fn given_lines_when_plus_and_minus_arrive_then_the_caret_reaches_their_first_nonblank() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\n  two\nthree");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "+");
    assert_eq!(buffer.caret(), 6);
    keys(&mut vim, &mut buffer, "+");
    assert_eq!(buffer.caret(), 10);
    keys(&mut vim, &mut buffer, "-");
    assert_eq!(buffer.caret(), 6);
}

#[rstest]
fn given_brackets_when_b_alias_objects_arrive_then_they_match_like_parentheses() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("a (inner) b");
    buffer.set_caret(4);
    keys(&mut vim, &mut buffer, "dib");
    assert_eq!(buffer.text(), "a () b");
    let mut other = Vim::starting_in(Mode::Normal);
    let mut braces = Buffer::new("a {inner} b");
    braces.set_caret(4);
    keys(&mut other, &mut braces, "daB");
    assert_eq!(braces.text(), "a  b");
}

#[rstest]
fn given_lines_when_colon_range_d_or_y_arrives_then_the_lines_go_to_the_register() {
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new("one\ntwo\nthree");
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, ":2,3y");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(register(&vim, '"'), Some("two\nthree"));
    assert_eq!(buffer.text(), "one\ntwo\nthree");
    keys(&mut vim, &mut buffer, ":2,3d");
    press(&mut vim, &mut buffer, Key::enter());
    assert_eq!(buffer.text(), "one\n");
    assert_eq!(register(&vim, '1'), Some("two\nthree"));
}

#[rstest]
fn given_insert_mode_when_c_g_arrives_then_the_host_is_asked_for_the_editor() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("words to edit");
    assert_eq!(
        press(&mut vim, &mut buffer, Key::ch('g').ctrl()),
        Outcome::Host(Command::ExternalEditor),
        "C-g did not name the external editor"
    );
    assert_eq!(
        buffer.text(),
        "words to edit",
        "the editor changed the words instead of asking the host"
    );
}

#[rstest]
fn given_han_words_when_w_arrives_then_the_run_of_han_is_one_word_and_the_mark_its_own() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好，世界。");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 2, "w did not take the two han as one word");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 3, "w did not stop on the comma");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 5, "w did not stop on the full stop");
}

#[rstest]
fn given_a_han_word_and_latin_when_w_arrives_then_the_scripts_are_two_words() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("中文abc");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 2, "w did not stop where the latin begins");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 4, "w did not land on the last latin letter");
}

#[rstest]
fn given_han_with_a_digit_between_when_w_arrives_then_the_digit_is_its_own_word() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好1吗");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 2, "w did not stop on the digit");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(
        buffer.caret(),
        3,
        "w did not stop on the han after the digit"
    );
}

#[rstest]
fn given_han_kana_and_hangul_when_w_arrives_then_each_script_is_its_own_word() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好かな한글");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 2, "w did not stop where the kana begins");
    press(&mut vim, &mut buffer, Key::ch('w'));
    assert_eq!(buffer.caret(), 4, "w did not stop where the hangul begins");
}

#[rstest]
fn given_a_han_word_when_yiw_arrives_then_the_whole_run_is_copied() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好，世界。");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "yiw");
    assert_eq!(register(&vim, '"'), Some("你好"));
    assert_eq!(buffer.text(), "你好，世界。");
}

#[rstest]
fn given_han_and_latin_when_yiw_arrives_then_only_the_han_is_copied() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("中文abc");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "yiw");
    assert_eq!(register(&vim, '"'), Some("中文"));
    assert_eq!(buffer.text(), "中文abc");
}

#[rstest]
fn given_han_kana_when_yiw_arrives_then_the_kana_word_is_copied_alone() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("かなカナ");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "yiw");
    assert_eq!(register(&vim, '"'), Some("かな"));
    assert_eq!(buffer.text(), "かなカナ");
}

#[rstest]
fn given_han_words_when_b_arrives_then_the_caret_walks_the_marks_back() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好，世界。");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(5);
    press(&mut vim, &mut buffer, Key::ch('b'));
    assert_eq!(
        buffer.caret(),
        3,
        "b did not stop on the start of the han word"
    );
    press(&mut vim, &mut buffer, Key::ch('b'));
    assert_eq!(buffer.caret(), 2, "b did not stop on the comma");
    press(&mut vim, &mut buffer, Key::ch('b'));
    assert_eq!(buffer.caret(), 0, "b did not stop on the first han");
}

#[rstest]
fn given_han_words_when_e_arrives_then_the_caret_ends_the_run() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好，世界。");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    press(&mut vim, &mut buffer, Key::ch('e'));
    assert_eq!(buffer.caret(), 1, "e did not end the han run");
    press(&mut vim, &mut buffer, Key::ch('e'));
    assert_eq!(buffer.caret(), 2, "e did not end the comma");
}

#[rstest]
fn given_a_han_word_when_daw_arrives_then_the_word_and_the_mark_stay_apart() {
    let mut vim = Vim::typing();
    let mut buffer = Buffer::new("你好，世界。");
    press(&mut vim, &mut buffer, Key::escape());
    buffer.set_caret(0);
    keys(&mut vim, &mut buffer, "daw");
    assert_eq!(buffer.text(), "，世界。");
    assert_eq!(register(&vim, '"'), Some("你好"));
}
