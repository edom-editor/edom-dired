//! Files and buffer removal, driven through `Editor::handle_key` against the in-memory file
//! system, and a few checks against the real one in a temporary directory.
//!
//! The tests of edom's `core/tests/files.rs` that need this package's code, moved here when
//! the packages left the edom repository (decision 0182).

use edom_example_config as example_config;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use edom_core::{Editor, KeyChord, KeyOutcome, KeySeq, MemFs, FILE_ERROR};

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

fn ran(command: &str) -> KeyOutcome {
    KeyOutcome::Ran {
        command: command.to_owned(),
    }
}

fn failed_kind(outcome: &KeyOutcome) -> &str {
    match outcome {
        KeyOutcome::Failed { error, .. } => &error.kind,
        other => panic!("expected a failure, got {other:?}"),
    }
}

/// An editor over an in-memory file system. Home is `/home/me`, the working directory is
/// `/home/me/proj`.
fn editor() -> (Editor, Arc<MemFs>) {
    let fs = Arc::new(MemFs::new());
    fs.set_home_dir("/home/me");
    fs.set_current_dir("/home/me/proj");
    fs.add_file("/home/me/proj/notes.txt", "alpha\nbeta\n");
    fs.add_file("/home/me/proj/Makefile", "all:\n");
    fs.add_file("/home/me/proj/.hidden", "h");
    fs.add_file("/home/me/proj/src/main.rs", "fn main() {}\n");
    fs.add_file("/home/me/proj/src/lib.rs", "");
    fs.add_file("/home/me/proj/docs/readme.md", "# Read me\n");
    fs.add_file("/etc/hosts", "localhost\n");
    let mut ed = example_config::editor_with(crate::packages());
    ed.set_file_system(fs.clone());
    (ed, fs)
}

/// `C-x C-f`, type `name` after the directory the prompt starts with, `RET`.
fn find(ed: &mut Editor, name: &str) -> KeyOutcome {
    assert_eq!(keys(ed, "C-x C-f"), ran("find-file"));
    type_str(ed, name);
    keys(ed, "RET")
}

fn matches(ed: &Editor) -> Vec<String> {
    let minibuffer = ed.minibuffer().expect("a prompt is active");
    (0..minibuffer.matches().len())
        .map(|i| minibuffer.matched(i).unwrap().text.clone())
        .collect()
}

// ----- find-file -------------------------------------------------------------------------------

// spec: core/files#R4
#[test]
fn files_that_cannot_be_edited_are_refused_and_leave_no_buffer() {
    let (mut ed, fs) = editor();
    fs.add_file("/home/me/proj/secret", "s");
    fs.set_mode("/home/me/proj/secret", 0o000);
    fs.add_file("/home/me/proj/latin1.txt", b"caf\xe9\n");
    fs.add_file("/home/me/proj/big.txt", "0123456789abcdef");
    ed.set_max_file_size(15);
    assert_eq!(ed.max_file_size(), 15);
    keys(&mut ed, "M-x");
    keys(&mut ed, "C-g");
    let nodes = ed.tree().len();

    for (file, message) in [
        (
            "secret",
            "file-error: Permission denied: /home/me/proj/secret",
        ),
        (
            "latin1.txt",
            "file-error: ~/proj/latin1.txt is not valid UTF-8 (first bad byte at offset 3)",
        ),
        (
            "big.txt",
            "file-error: ~/proj/big.txt is 0.0 MiB and exceeds the limit of 0.0 MiB for \
             opening a file",
        ),
        ("nowhere/", "file-error: No such directory: ~/proj/nowhere"),
    ] {
        let outcome = find(&mut ed, file);
        // `docs` completes to `docs/` first; the second RET accepts the directory.
        let outcome = match ed.minibuffer() {
            Some(_) => keys(&mut ed, "RET"),
            None => outcome,
        };
        assert_eq!(failed_kind(&outcome), FILE_ERROR, "{file}");
        assert_eq!(ed.message(), Some(message), "{file}");
        assert_eq!(ed.current_buffer(), 1, "{file}");
        assert_eq!(ed.tree().len(), nodes, "{file}");
    }
    // The file that was refused is untouched.
    assert_eq!(fs.file("/home/me/proj/latin1.txt").unwrap(), b"caf\xe9\n");

    // A file exactly at the limit opens.
    ed.set_max_file_size(16);
    assert_eq!(find(&mut ed, "big.txt"), ran("find-file"));
    assert_eq!(ed.text(), "0123456789abcdef");

    // A directory is not refused: it opens in dired (docs/design/decisions/dired.md).
    // From a dired buffer the prompt starts in its directory.
    for (dir, path) in [("docs", "/home/me/proj/docs"), ("..", "/home/me/proj")] {
        find(&mut ed, dir);
        // `docs` completes to `docs/` first; the second RET accepts the directory.
        if ed.minibuffer().is_some() {
            keys(&mut ed, "RET");
        }
        let id = ed.current_buffer();
        assert_eq!(
            ed.directory_shown(id).as_deref(),
            Some(Path::new(path)),
            "{dir}"
        );
    }
}

// ----- startup ---------------------------------------------------------------------------------

// spec: core/files#R1
#[test]
fn open_file_visits_paths_relative_to_the_working_directory() {
    let (mut ed, _fs) = editor();
    let main = ed.open_file("src/main.rs").unwrap();
    assert_eq!(ed.current_buffer(), main);
    assert_eq!(
        ed.buffer_file(main),
        Some(Path::new("/home/me/proj/src/main.rs"))
    );
    let new = ed.open_file("fresh.txt").unwrap();
    assert_eq!(ed.text(), "");
    assert_eq!(
        ed.buffer_file(new),
        Some(Path::new("/home/me/proj/fresh.txt"))
    );
    // A directory opens in dired.
    let docs = ed.open_file("docs").unwrap();
    assert_eq!(ed.current_buffer(), docs);
    assert_eq!(
        ed.directory_shown(docs).as_deref(),
        Some(Path::new("/home/me/proj/docs"))
    );
    ed.switch_to_buffer(new).unwrap();
    assert_eq!(ed.default_directory(main), Path::new("/home/me/proj/src"));
    assert_eq!(ed.default_directory(1), Path::new("/home/me/proj"));
    // visit_file does not switch.
    let notes = ed.visit_file("notes.txt").unwrap();
    assert_eq!(ed.current_buffer(), new);
    assert_eq!(ed.recent_buffers(), [new, docs, main, 1, notes]);
}

// ----- the real file system --------------------------------------------------------------------

/// A directory under the system's temporary directory that is removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("edom-core-test-{}-{n}-{tag}", std::process::id()));
        std::fs::create_dir(&path).expect("a fresh temporary directory");
        // The system's temporary directory is reached through a link on macOS.
        TempDir(path.canonicalize().expect("the directory exists"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// spec: core/files#R4
#[test]
fn real_fs_refuses_bad_utf8_and_large_files_and_completes_paths() {
    let dir = TempDir::new("read");
    std::fs::write(dir.path("bad.bin"), b"\xc3\x28").unwrap();
    std::fs::write(dir.path("big.txt"), vec![b'a'; 4096]).unwrap();
    std::fs::write(dir.path(".dot"), "").unwrap();
    std::fs::create_dir(dir.path("sub")).unwrap();

    let mut ed = example_config::editor_with(crate::packages());
    let error = ed.open_file(dir.path("bad.bin")).unwrap_err();
    assert_eq!(error.kind, FILE_ERROR);
    assert!(error
        .message
        .ends_with("is not valid UTF-8 (first bad byte at offset 0)"));
    assert_eq!(std::fs::read(dir.path("bad.bin")).unwrap(), b"\xc3\x28");

    ed.set_max_file_size(4095);
    let error = ed.open_file(dir.path("big.txt")).unwrap_err();
    assert!(
        error.message.contains("exceeds the limit"),
        "{}",
        error.message
    );
    let sub = ed.open_file(dir.path("sub")).unwrap();
    assert!(
        ed.directory_shown(sub).is_some(),
        "a directory opens in dired"
    );
    ed.switch_to_buffer(1).unwrap();
    ed.set_max_file_size(4096);
    ed.open_file(dir.path("big.txt")).unwrap();
    assert_eq!(ed.buffer(ed.current_buffer()).unwrap().len_chars(), 4096);

    // The prompt starts in the file's directory and lists it, the file opened last first
    // (edom decision 0200).
    keys(&mut ed, "C-x C-f");
    assert_eq!(matches(&ed), ["big.txt", "bad.bin", "sub/", ".dot"]);
    keys(&mut ed, "C-g");
}
