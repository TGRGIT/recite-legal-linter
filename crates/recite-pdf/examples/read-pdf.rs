//! What the reader made of a file, for when a PDF reads badly.
//!
//!     cargo run -p recite-pdf --example read-pdf -- brief.pdf
//!
//! Every block it found, with its page, whether it is a footnote, and the stretches it
//! read as emphasised — which is the half of the answer the JSON makes hard to see.

#![expect(
    clippy::disallowed_methods,
    reason = "a command-line example that reads a PDF off the disk so a human can see the JSON"
)]

use std::{env, fs};

use recite_reading::{Emphasis, Reading};

fn main() {
    let path = env::args().nth(1).expect("usage: read-pdf <file.pdf>");
    let bytes = fs::read(&path).expect("read the file");
    let json = recite_pdf::read(&bytes)
        .map_err(|_| "not a PDF this reader can open")
        .expect("a PDF");
    let reading: Reading = serde_json::from_str(&json).expect("its own JSON");

    for block in &reading.blocks {
        let emphasis: Vec<&str> = block
            .spans
            .iter()
            .filter(|&&(_, _, flags)| flags & (Emphasis::ITALIC | Emphasis::UNDERLINE) != 0)
            .filter_map(|&(start, end, _)| block.text.get(start..end))
            .collect();
        println!(
            "── page {} {}\n   {}\n   emphasis {emphasis:?}",
            block.page,
            match &block.note {
                Some(n) => format!("footnote {n}"),
                None => "body".to_string(),
            },
            block.text
        );
    }
    for warning in &reading.warnings {
        println!("!! {warning}");
    }
}
