//! Read aloud: the pronunciation list as a `.txt` file (`design.md` D3, Rules file): the file dialogs, reading and writing.
//! One `word = spoken as` per line, as the html writes it. What an imported line does to the list is in `pronbox.rs`.

use std::path::Path;

/// The largest file taken (as the html).
const MOST_BYTES: u64 = 200_000;

fn dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("Text", &["txt"])
}

/// Asks for a file and reads it, without a byte order mark. None: cancelled.
pub fn pick() -> Option<Result<String, String>> {
    let path = dialog().pick_file()?;
    Some(read(&path))
}

fn read(path: &Path) -> Result<String, String> {
    let fail = |e: std::io::Error| format!("Could not read that file: {e}");
    if std::fs::metadata(path).map_err(fail)?.len() > MOST_BYTES {
        return Err("That file is too big for a pronunciation list.".to_owned());
    }
    let text = std::fs::read_to_string(path).map_err(fail)?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

/// Asks where to and writes `lines` (one rule each). `book`: the path of the book whose list it is, named in the first line.
/// None: cancelled.
pub fn save(book: Option<&str>, lines: &str) -> Option<Result<(), String>> {
    let path = dialog().set_file_name("pronunciations.txt").save_file()?;
    let name = book.and_then(|b| Path::new(b).file_stem()).map(|n| n.to_string_lossy().into_owned());
    let head = name.map_or_else(String::new, |n| format!("# book: {n}\n"));
    let text = format!("{head}{lines}").replace('\n', "\r\n");
    Some(std::fs::write(&path, text).map_err(|e| format!("Could not write that file: {e}")))
}
