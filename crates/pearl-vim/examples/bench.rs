//! A small timing table for Vim's hot paths: run with
//! `cargo run --release --example bench`.

use pearl_text::{Buffer, Key};
use pearl_vim::{Mode, Vim};
use std::time::Instant;

fn main() {
    let text = (1..=400)
        .map(|n| format!("line {n} alpha beta gamma delta\n"))
        .collect::<String>();
    let mut vim = Vim::starting_in(Mode::Normal);
    let mut buffer = Buffer::new(&text);
    buffer.set_caret(0);

    let start = Instant::now();
    for _ in 0..20_000 {
        let map = vim.map();
        vim.handle(Key::ch('w'), &mut buffer, &map);
        vim.handle(Key::ch('b'), &mut buffer, &map);
    }
    println!("word motions x40000: {:?}", start.elapsed());

    let start = Instant::now();
    for _ in 0..2_000 {
        let map = vim.map();
        vim.handle(Key::ch('j'), &mut buffer, &map);
        vim.handle(Key::ch('k'), &mut buffer, &map);
    }
    println!("line motions x4000: {:?}", start.elapsed());

    let start = Instant::now();
    for _ in 0..5_000 {
        let map = vim.map();
        vim.handle(Key::ch('i'), &mut buffer, &map);
        vim.handle(Key::ch('x'), &mut buffer, &map);
        vim.handle(Key::escape(), &mut buffer, &map);
    }
    println!("insert/escape x5000: {:?}", start.elapsed());

    buffer.set_caret(0);
    let start = Instant::now();
    for _ in 0..1_000 {
        for key in "/gamma\r".chars() {
            let map = vim.map();
            let key = if key == '\r' {
                Key::enter()
            } else {
                Key::ch(key)
            };
            vim.handle(key, &mut buffer, &map);
        }
    }
    println!("search x1000: {:?}", start.elapsed());
}
