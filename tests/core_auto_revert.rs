//! Files that change on disk (FILES-0016): auto-revert, the question before editing a buffer
//! whose file changed, the question before saving over it, deleted files. Driven through
//! `Editor::handle_key` against the in-memory file system, whose clock is the test's: the
//! checks run with `Editor::auto_revert_check_now`, so nothing waits for the watcher's
//! interval.
//!
//! The tests of edom's `core/tests/auto_revert.rs` that need this package's code, moved here when
//! the packages left the edom repository (decision 0182).

use edom_example_config as example_config;

use std::sync::Arc;

use edom_core::{BufferId, Editor, MemFs, Value, GLOBAL_AUTO_REVERT_NON_FILE_BUFFERS};

const NOTES: &str = "/home/me/proj/notes.txt";

/// An editor over an in-memory file system with `notes.txt` open ("alpha\nbeta\n").
fn editor() -> (Editor, Arc<MemFs>, BufferId) {
    let fs = Arc::new(MemFs::new());
    fs.set_home_dir("/home/me");
    fs.set_current_dir("/home/me/proj");
    fs.add_file(NOTES, "alpha\nbeta\n");
    let mut ed = example_config::editor_with(crate::packages());
    ed.set_file_system(fs.clone());
    let id = ed.open_file(NOTES).unwrap();
    (ed, fs, id)
}

// spec: core/files#R40
#[test]
fn directory_buffers_are_listed_again_only_when_asked() {
    let (mut ed, fs, _id) = editor();
    let dir = ed.open_file("/home/me/proj").unwrap();
    assert!(!ed.auto_reverts(dir), "off by default, as in Emacs");
    fs.add_file("/home/me/proj/fresh.txt", "");
    ed.auto_revert_check_now();
    assert!(!ed.buffer(dir).unwrap().text().contains("fresh.txt"));

    ed.set_setting(GLOBAL_AUTO_REVERT_NON_FILE_BUFFERS, Value::Bool(true))
        .unwrap();
    assert!(ed.auto_reverts(dir));
    // The first look stamps the directory as it is; a change after that lists it again.
    ed.auto_revert_check_now();
    fs.add_file("/home/me/proj/later.txt", "");
    assert!(ed.auto_revert_check_now());
    let listing = ed.buffer(dir).unwrap().text();
    assert!(listing.contains("later.txt"), "{listing}");
}
