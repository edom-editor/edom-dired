//! `move-this-file`, `copy-this-file` and `delete-this-file` (`SPC f R`, `SPC f C`,
//! `SPC f D`) against the in-memory file system, and once against a temporary directory.
//!
//! The tests of edom's `core/tests/this_file.rs` that need this package's code, moved here when
//! the packages left the edom repository (decision 0182).

use edom_example_config as example_config;

use edom_api::host::Host;
use std::sync::Arc;

use edom_core::{Editor, KeyChord, KeyOutcome, KeySeq, MemFs, Value};
use edom_dired::Dired;

fn type_str(ed: &mut Editor, text: &str) {
    for c in text.chars() {
        ed.handle_key(KeyChord::char(c));
    }
}

fn keys(ed: &mut Editor, seq: &str) -> KeyOutcome {
    let seq: KeySeq = seq.parse().unwrap();
    let mut last = KeyOutcome::Pending;
    for chord in seq.chords() {
        last = ed.handle_key(*chord);
    }
    last
}

fn run(ed: &mut Editor, command: &str, arg: &str) -> KeyOutcome {
    ed.run_command_with_args(command, None, vec![Value::Str(arg.to_owned())])
}

fn answer(ed: &mut Editor, text: &str) -> KeyOutcome {
    type_str(ed, text);
    keys(ed, "RET")
}

/// Home is `/home/me`, the working directory `/home/me/proj`.
fn editor() -> (Editor, Arc<MemFs>) {
    let fs = Arc::new(MemFs::new());
    fs.set_home_dir("/home/me");
    fs.set_current_dir("/home/me/proj");
    fs.add_file("/home/me/proj/notes.txt", "alpha\nbeta\n");
    fs.add_file("/home/me/proj/Makefile", "all:\n");
    fs.add_dir("/home/me/proj/docs");
    let mut ed = example_config::editor_with(crate::packages());
    ed.set_file_system(fs.clone());
    (ed, fs)
}

// spec: core/files#R29, core/files#R30, core/files#R31
#[test]
fn dired_buffers_of_both_directories_are_listed_again() {
    let (mut ed, _fs) = editor();
    let proj = ed.api().dired("/home/me/proj").unwrap();
    let docs = ed.api().dired("/home/me/proj/docs").unwrap();
    let names = |ed: &Editor, id| -> Vec<String> {
        ed.view()
            .dired_entries(id)
            .into_iter()
            .map(|(n, _)| n)
            .collect()
    };
    assert!(names(&ed, proj).contains(&"notes.txt".to_owned()));
    assert!(!names(&ed, docs).contains(&"notes.txt".to_owned()));
    ed.open_file("/home/me/proj/notes.txt").unwrap();
    run(&mut ed, "move-this-file", "docs/");
    assert!(!names(&ed, proj).contains(&"notes.txt".to_owned()));
    assert!(names(&ed, docs).contains(&"notes.txt".to_owned()));
    run(&mut ed, "copy-this-file", "/home/me/proj/");
    assert!(names(&ed, proj).contains(&"notes.txt".to_owned()));
    ed.run_command("delete-this-file", None);
    answer(&mut ed, "yes");
    assert!(!names(&ed, proj).contains(&"notes.txt".to_owned()));
    assert!(names(&ed, docs).contains(&"notes.txt".to_owned()));
}
