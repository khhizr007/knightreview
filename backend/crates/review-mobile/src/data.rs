//! The opening data the server loads from `backend/data`, compiled into the app.

use review_server::openings::{KeyBook, OpeningBook};

/// `backend/data/openings/*.tsv`, in the order `OpeningBook::load_dir` reads them (by name).
const OPENING_LINES: [&str; 5] = [
    include_str!("../../../data/openings/a.tsv"),
    include_str!("../../../data/openings/b.tsv"),
    include_str!("../../../data/openings/c.tsv"),
    include_str!("../../../data/openings/d.tsv"),
    include_str!("../../../data/openings/e.tsv"),
];

/// `backend/data/book/book.bin`, the server's `BOOK_FILE`.
const KEY_BOOK: &[u8] = include_bytes!("../../../data/book/book.bin");

/// The opening book the server builds from the same files (`review_server::load_openings`).
pub fn opening_book() -> OpeningBook {
    let mut book = OpeningBook::empty();
    for text in OPENING_LINES {
        book.add_tsv(text);
    }
    let keys = KeyBook::from_bytes(KEY_BOOK).expect("the bundled book.bin is valid");
    book.with_keys(keys)
}
