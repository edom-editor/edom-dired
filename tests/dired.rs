//! Dired, driven through `Editor::handle_key` with evil on (the owner's keys,
//! evil-collection's dired map) against the in-memory file system, and the new file
//! primitives against the real one. See docs/design/decisions/dired.md.

use edom_example_config as example_config;

use edom_api::host::Host;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use edom_core::{Editor, KeyOutcome, LocalTime, MemFs, SavedContent, READ_ONLY};
use edom_dired::{Dired, DIRED_EMACS_LAYER, DIRED_NORMAL_LAYER};
use edom_test_support::{keys, type_str};

fn ran(command: &str) -> KeyOutcome {
    KeyOutcome::Ran {
        command: command.to_owned(),
    }
}

/// Answer the open prompt with `answer` (typed after whatever input it starts with).
/// A directory that completion enters is accepted with a second `RET`.
fn answer(ed: &mut Editor, answer: &str) -> KeyOutcome {
    let asked = prompt(ed);
    type_str(ed, answer);
    let outcome = keys(ed, "RET");
    match ed.minibuffer() {
        Some(open) if open.prompt() == asked => keys(ed, "RET"),
        _ => outcome,
    }
}

fn prompt(ed: &Editor) -> String {
    ed.minibuffer()
        .expect("a prompt is open")
        .prompt()
        .to_owned()
}

fn input(ed: &Editor) -> String {
    let minibuffer = ed.minibuffer().expect("a prompt is open");
    ed.buffer(minibuffer.buffer()).unwrap().text()
}

/// The in-memory file system of these tests, and an editor with evil on over it, visiting
/// `/home/me/proj/notes.txt`.
fn editor() -> (Editor, Arc<MemFs>) {
    let fs = Arc::new(MemFs::new());
    fs.set_home_dir("/home/me");
    fs.set_current_dir("/home/me/proj");
    fs.add_file("/home/me/proj/notes.txt", "alpha\nbeta\n");
    fs.add_file("/home/me/proj/Makefile", "all:\n");
    fs.add_file("/home/me/proj/.hidden", "h");
    fs.add_file("/home/me/proj/src/main.rs", "fn main() {}\n");
    fs.add_file("/home/me/proj/src/lib.rs", "");
    fs.add_dir("/home/me/proj/docs");
    // Every file was modified an hour before the editor's clock, in UTC.
    fs.set_modified(Some(NOW - 3600));
    let mut ed = example_config::editor_with(crate::packages());
    ed.set_clock(|| NOW as u64);
    ed.api().set_dired_time_format(utc, true);
    ed.set_file_system(fs.clone());
    ed.set_evil(true);
    ed.open_file("/home/me/proj/notes.txt").unwrap();
    (ed, fs)
}

/// The editor's clock in these tests: 2023-11-14 22:13:20 UTC.
const NOW: i64 = 1_700_000_000;

/// The date and time in UTC.
fn utc(secs: i64) -> Option<LocalTime> {
    Some(edom_api::time::utc_time(secs))
}

fn names(ed: &Editor) -> Vec<String> {
    ed.view()
        .dired_entries(ed.current_buffer())
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

fn at_point(ed: &Editor) -> Option<String> {
    ed.view().dired_entry_at_point(ed.current_buffer())
}

fn marks(ed: &Editor) -> String {
    ed.view()
        .dired_entries(ed.current_buffer())
        .into_iter()
        .map(|(_, mark)| mark)
        .collect()
}

/// Put point on the entry `name`.
fn goto(ed: &mut Editor, name: &str) {
    keys(ed, "g g");
    for _ in 0..50 {
        if at_point(ed).as_deref() == Some(name) {
            return;
        }
        keys(ed, "j");
    }
    panic!("no entry {name}");
}

// spec: packages/dired#R1, packages/dired#R3, packages/dired#R4, packages/dired#R6
// spec: packages/dired#R10
#[test]
fn spc_d_lists_the_directory_of_the_file_with_point_on_it() {
    let (mut ed, _fs) = editor();
    assert_eq!(keys(&mut ed, "SPC d"), ran("dired-jump"));
    let id = ed.current_buffer();
    assert!(ed.api().is_dired(id));
    assert_eq!(ed.buffer_name(id), Some("proj"));
    assert_eq!(ed.major_mode(id), Some("dired-mode"));
    assert!(ed.derived_mode_p(id, "special-mode"));
    assert_eq!(ed.buffer_mode_name(id), "Dired");
    assert_eq!(
        ed.view().dired_directory(id),
        Some(Path::new("/home/me/proj"))
    );
    assert_eq!(
        ed.text(),
        "  ~/proj:\n\
         \x20 drwxr-xr-x  2 me staff  0 11-14 21:13 .\n\
         \x20 drwxr-xr-x  2 me staff  0 11-14 21:13 ..\n\
         \x20 -rw-r--r--  1 me staff  1 11-14 21:13 .hidden\n\
         \x20 -rw-r--r--  1 me staff  5 11-14 21:13 Makefile\n\
         \x20 drwxr-xr-x  2 me staff  0 11-14 21:13 docs\n\
         \x20 -rw-r--r--  1 me staff 11 11-14 21:13 notes.txt\n\
         \x20 drwxr-xr-x  2 me staff  0 11-14 21:13 src\n",
        "ls-lisp's long format, ending in a newline as dired's listing does"
    );
    assert_eq!(at_point(&ed).as_deref(), Some("notes.txt"));
    // Point is on the name, as dired-next-line leaves it.
    let leaf = ed.buffer(id).unwrap();
    assert_eq!(
        leaf.point() - leaf.line_start(leaf.line_of(leaf.point())),
        40
    );

    // The listing is a view: not in the log, not editable.
    assert!(ed.log().iter().all(|txn| txn.buffer != id));
    let error = ed.apply_ops(
        id,
        &[edom_core::Op::Insert {
            pos: 0,
            text: "x".into(),
        }],
        edom_core::TxnSource::User,
        None,
    );
    assert_eq!(error.unwrap_err().kind, READ_ONLY);

    // `SPC d` in dired goes up, as dired-jump does.
    assert_eq!(keys(&mut ed, "SPC d"), ran("dired-jump"));
    assert_eq!(
        ed.view().dired_directory(ed.current_buffer()),
        Some(Path::new("/home/me"))
    );
    assert_eq!(at_point(&ed).as_deref(), Some("proj"));
}

// spec: packages/dired#R8, packages/dired#R9, packages/dired#R10
#[test]
fn j_k_ret_and_minus_move_and_open() {
    let (mut ed, _fs) = editor();
    let notes = ed.current_buffer();
    keys(&mut ed, "SPC d");
    let proj = ed.current_buffer();
    assert_eq!(keys(&mut ed, "j"), ran("dired-next-line"));
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    // The last entry stays the last.
    keys(&mut ed, "j");
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    assert_eq!(keys(&mut ed, "k"), ran("dired-previous-line"));
    assert_eq!(at_point(&ed).as_deref(), Some("notes.txt"));
    keys(&mut ed, "3 k");
    assert_eq!(at_point(&ed).as_deref(), Some(".hidden"));

    // RET on a directory lists it; `-` and `^` go back up with point on it.
    goto(&mut ed, "src");
    assert_eq!(keys(&mut ed, "RET"), ran("dired-find-file"));
    assert_eq!(names(&ed), [".", "..", "lib.rs", "main.rs"]);
    assert_eq!(ed.buffer_name(ed.current_buffer()), Some("src"));
    assert_eq!(keys(&mut ed, "-"), ran("dired-up-directory"));
    assert_eq!(
        ed.current_buffer(),
        proj,
        "the directory's buffer is reused"
    );
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    keys(&mut ed, "RET");
    assert_eq!(keys(&mut ed, "^"), ran("dired-up-directory"));
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    // RET on `..` too.
    keys(&mut ed, "RET");
    goto(&mut ed, "..");
    keys(&mut ed, "RET");
    assert_eq!(ed.current_buffer(), proj);
    assert_eq!(at_point(&ed).as_deref(), Some("src"));

    // RET on a file visits it; the buffer that visits it already is reused.
    goto(&mut ed, "notes.txt");
    keys(&mut ed, "RET");
    assert_eq!(ed.current_buffer(), notes);
    goto_dired_file(&mut ed, "Makefile");
    assert_eq!(ed.text(), "all:\n");
    assert_eq!(
        ed.buffer_file(ed.current_buffer()),
        Some(Path::new("/home/me/proj/Makefile"))
    );

    // `q` shows the buffer shown before; the dired buffer stays.
    keys(&mut ed, "SPC d");
    assert_eq!(ed.current_buffer(), proj);
    assert_eq!(keys(&mut ed, "q"), ran("quit-window"));
    assert_ne!(ed.current_buffer(), proj);
    assert!(ed.api().is_dired(proj));

    // The leader still works in dired, and evil's own keys where dired binds nothing.
    keys(&mut ed, "SPC d");
    // `G` goes to the end, the empty line after the last entry, as evil's `G` does on
    // dired's listing in Emacs; `k` is back on the last entry.
    keys(&mut ed, "G");
    assert_eq!(at_point(&ed), None);
    keys(&mut ed, "k");
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    keys(&mut ed, "g g");
    assert_eq!(ed.buffer(proj).unwrap().line_of(ed.point()), 0);
    let found = ed.describe_key(&"SPC d".parse().unwrap()).unwrap();
    assert_eq!(found.command, "dired-jump");
    let found = ed.describe_key(&"m".parse().unwrap()).unwrap();
    assert_eq!(
        (found.command.as_str(), found.layer.as_str()),
        ("dired-mark", DIRED_NORMAL_LAYER)
    );
}

/// `SPC d` from wherever, then RET on `name`.
fn goto_dired_file(ed: &mut Editor, name: &str) {
    keys(ed, "SPC d");
    goto(ed, name);
    keys(ed, "RET");
}

// spec: packages/dired#R2, packages/dired#R3
#[test]
fn find_file_and_dired_open_directories() {
    let (mut ed, _fs) = editor();
    keys(&mut ed, "SPC .");
    type_str(&mut ed, "src/");
    assert_eq!(keys(&mut ed, "RET"), ran("find-file"));
    assert_eq!(
        ed.view().dired_directory(ed.current_buffer()),
        Some(Path::new("/home/me/proj/src"))
    );
    // From a dired buffer, file prompts start in its directory.
    keys(&mut ed, "SPC .");
    assert_eq!(input(&ed), "~/proj/src/");
    keys(&mut ed, "C-g");

    assert_eq!(keys(&mut ed, "C-x d"), ran("dired"));
    assert_eq!(prompt(&ed), "Dired (directory): ");
    answer(&mut ed, "../docs");
    assert_eq!(
        ed.view().dired_directory(ed.current_buffer()),
        Some(Path::new("/home/me/proj/docs"))
    );
    assert_eq!(names(&ed), [".", ".."]);
    assert_eq!(at_point(&ed).as_deref(), Some("."));
}

/// A deletion that fails does not stop the others, and the message counts the failures, as
/// Emacs's dired says them.
// spec: packages/dired#R28
#[test]
fn a_failed_deletion_does_not_stop_the_others() {
    let (mut ed, fs) = editor();
    keys(&mut ed, "SPC d");
    fs.fail(
        edom_core::fs::MemOp::RemoveDir,
        edom_core::FsErrorKind::PermissionDenied,
    );
    goto(&mut ed, "docs");
    keys(&mut ed, "m");
    goto(&mut ed, "notes.txt");
    keys(&mut ed, "m");
    keys(&mut ed, "D");
    assert_eq!(prompt(&ed), "Delete 2 files? (yes or no) ");
    assert!(matches!(answer(&mut ed, "yes"), KeyOutcome::Failed { .. }));
    let said = ed.message().unwrap_or_default().to_owned();
    assert!(
        said.starts_with("file-error: 1 of 2 deletions failed: "),
        "{said}"
    );
    assert!(fs.file("/home/me/proj/notes.txt").is_none());
    assert!(fs.metadata_is_dir("/home/me/proj/docs"));
    assert_eq!(
        names(&ed),
        [".", "..", ".hidden", "Makefile", "docs", "src"]
    );
}

// spec: packages/dired#R12, packages/dired#R13, packages/dired#R14, packages/dired#R15
// spec: packages/dired#R16, packages/dired#R23
#[test]
fn marks_flags_and_deletion() {
    let (mut ed, fs) = editor();
    keys(&mut ed, "SPC d");
    let proj = ed.current_buffer();
    // `m` marks and moves on; `.` and `..` are never marked.
    goto(&mut ed, ".");
    keys(&mut ed, "m m m");
    assert_eq!(marks(&ed), "  *    ");
    assert_eq!(at_point(&ed).as_deref(), Some("Makefile"));
    keys(&mut ed, "2 m");
    assert_eq!(marks(&ed), "  ***  ");
    // The mark column of the buffer shows them.
    let line = |ed: &Editor, n: usize| ed.text().lines().nth(n).unwrap().to_owned();
    assert_eq!(
        line(&ed, 4),
        "* -rw-r--r--  1 me staff  5 11-14 21:13 Makefile"
    );
    assert_eq!(at_point(&ed).as_deref(), Some("notes.txt"));
    // `u` on an unmarked entry only moves on.
    keys(&mut ed, "u");
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    keys(&mut ed, "k k u");
    assert_eq!(marks(&ed), "  **   ");
    assert_eq!(keys(&mut ed, "t"), ran("dired-toggle-marks"));
    assert_eq!(marks(&ed), "    ***");
    assert_eq!(keys(&mut ed, "U"), ran("dired-unmark-all-marks"));
    assert_eq!(marks(&ed), "       ");
    assert!(!ed.buffer_modified(proj), "marks are not edits");

    // `d` flags; `x` deletes the flagged after a yes.
    goto(&mut ed, "Makefile");
    assert_eq!(keys(&mut ed, "d"), ran("dired-flag-file-deletion"));
    assert_eq!(marks(&ed), "   D   ");
    assert_eq!(
        line(&ed, 4),
        "D -rw-r--r--  1 me staff  5 11-14 21:13 Makefile"
    );
    assert_eq!(keys(&mut ed, "x"), ran("dired-do-flagged-delete"));
    assert_eq!(prompt(&ed), "Delete Makefile? (yes or no) ");
    answer(&mut ed, "no");
    assert!(fs.file("/home/me/proj/Makefile").is_some());
    assert_eq!(ed.message(), Some("Cancelled"));
    keys(&mut ed, "x");
    answer(&mut ed, "yes");
    assert!(fs.file("/home/me/proj/Makefile").is_none());
    assert_eq!(
        names(&ed),
        [".", "..", ".hidden", "docs", "notes.txt", "src"]
    );
    assert_eq!(ed.message(), Some("1 deletion done"));
    keys(&mut ed, "x");
    assert_eq!(ed.message(), Some("(No deletions requested)"));
    assert!(ed.minibuffer().is_none());

    // `D` deletes the marked, or the entry at point; a directory with files says it
    // recurses.
    goto(&mut ed, "src");
    assert_eq!(keys(&mut ed, "D"), ran("dired-do-delete"));
    assert_eq!(prompt(&ed), "Recursively delete src? (yes or no) ");
    answer(&mut ed, "yes");
    assert!(fs.file("/home/me/proj/src/main.rs").is_none());
    assert!(!fs
        .files()
        .iter()
        .any(|p| p.starts_with("/home/me/proj/src")));
    goto(&mut ed, ".hidden");
    keys(&mut ed, "m");
    goto(&mut ed, "docs");
    keys(&mut ed, "m");
    keys(&mut ed, "D");
    assert_eq!(prompt(&ed), "Delete 2 files? (yes or no) ");
    answer(&mut ed, "yes");
    assert_eq!(names(&ed), [".", "..", "notes.txt"]);
    assert_eq!(ed.message(), Some("2 deletions done"));
    // Nothing to act on on `.`.
    goto(&mut ed, ".");
    assert!(matches!(keys(&mut ed, "D"), KeyOutcome::Failed { .. }));
}

// spec: packages/dired#R17, packages/dired#R18, packages/dired#R19, packages/dired#R20
#[test]
fn rename_and_copy_ask_for_a_target_and_before_replacing() {
    let (mut ed, fs) = editor();
    let notes = ed.current_buffer();
    keys(&mut ed, "SPC d");
    goto(&mut ed, "notes.txt");
    assert_eq!(keys(&mut ed, "R"), ran("dired-do-rename"));
    assert_eq!(prompt(&ed), "Rename notes.txt to: ");
    assert_eq!(input(&ed), "~/proj/");
    answer(&mut ed, "todo.txt");
    assert_eq!(ed.message(), Some("Moved 1 file"));
    assert!(fs.file("/home/me/proj/notes.txt").is_none());
    assert_eq!(fs.file("/home/me/proj/todo.txt").unwrap(), b"alpha\nbeta\n");
    assert_eq!(at_point(&ed).as_deref(), Some("todo.txt"), "point follows");
    // The buffer that visited it follows it.
    assert_eq!(
        ed.buffer_file(notes),
        Some(Path::new("/home/me/proj/todo.txt"))
    );
    assert_eq!(ed.buffer_name(notes), Some("todo.txt"));

    // Into a directory, and over a file only after a yes.
    keys(&mut ed, "R");
    answer(&mut ed, "src");
    assert_eq!(
        fs.file("/home/me/proj/src/todo.txt").unwrap(),
        b"alpha\nbeta\n"
    );
    goto(&mut ed, "Makefile");
    keys(&mut ed, "C");
    assert_eq!(prompt(&ed), "Copy Makefile to: ");
    answer(&mut ed, "src/main.rs");
    assert_eq!(
        prompt(&ed),
        "File ~/proj/src/main.rs exists; overwrite? (yes or no) "
    );
    answer(&mut ed, "no");
    assert_eq!(
        fs.file("/home/me/proj/src/main.rs").unwrap(),
        b"fn main() {}\n"
    );
    keys(&mut ed, "C");
    answer(&mut ed, "src/main.rs");
    answer(&mut ed, "yes");
    assert_eq!(fs.file("/home/me/proj/src/main.rs").unwrap(), b"all:\n");
    assert_eq!(
        fs.file("/home/me/proj/Makefile").unwrap(),
        b"all:\n",
        "copied"
    );
    assert_eq!(ed.message(), Some("Copied 1 file"));

    // Several marked entries go into a directory; a directory is copied whole.
    goto(&mut ed, ".hidden");
    keys(&mut ed, "m");
    goto(&mut ed, "src");
    keys(&mut ed, "m");
    keys(&mut ed, "C");
    assert_eq!(prompt(&ed), "Copy 2 files to: ");
    answer(&mut ed, "docs");
    assert_eq!(fs.file("/home/me/proj/docs/.hidden").unwrap(), b"h");
    assert_eq!(fs.file("/home/me/proj/docs/src/lib.rs").unwrap(), b"");
    assert_eq!(
        fs.file("/home/me/proj/docs/src/todo.txt").unwrap(),
        b"alpha\nbeta\n"
    );
    assert_eq!(ed.message(), Some("Copied 2 files"));
    // Several cannot go to one name that is not a directory.
    keys(&mut ed, "R");
    assert_eq!(prompt(&ed), "Move 2 files to: ");
    assert!(matches!(
        answer(&mut ed, "nowhere"),
        KeyOutcome::Failed { .. }
    ));
    // A directory moves with what is in it, and the buffers visiting files in it follow.
    keys(&mut ed, "U");
    let todo = ed.visit_file("/home/me/proj/src/todo.txt").unwrap();
    goto(&mut ed, "src");
    keys(&mut ed, "R");
    answer(&mut ed, "lib");
    assert_eq!(fs.file("/home/me/proj/lib/main.rs").unwrap(), b"all:\n");
    assert!(!fs
        .files()
        .iter()
        .any(|p| p.starts_with("/home/me/proj/src")));
    assert_eq!(
        ed.buffer_file(todo),
        Some(Path::new("/home/me/proj/lib/todo.txt"))
    );
}

// spec: packages/dired#R11, packages/dired#R12, packages/dired#R21
#[test]
fn plus_creates_directories_and_g_r_refreshes() {
    let (mut ed, fs) = editor();
    keys(&mut ed, "SPC d");
    assert_eq!(keys(&mut ed, "+"), ran("dired-create-directory"));
    assert_eq!(prompt(&ed), "Create directory: ");
    answer(&mut ed, "new");
    assert_eq!(at_point(&ed).as_deref(), Some("new"));
    keys(&mut ed, "+");
    answer(&mut ed, "a/b/c");
    assert!(fs.metadata_is_dir("/home/me/proj/a/b/c"));
    keys(&mut ed, "+");
    assert!(matches!(answer(&mut ed, "new"), KeyOutcome::Failed { .. }));
    assert_eq!(ed.message(), Some("file-error: ~/proj/new exists"));

    // A change made elsewhere shows after `g r`, which keeps marks and point.
    goto(&mut ed, "docs");
    keys(&mut ed, "m k");
    fs.add_file("/home/me/proj/added", "x");
    assert!(!names(&ed).contains(&"added".to_owned()));
    assert_eq!(keys(&mut ed, "g r"), ran("revert-buffer"));
    assert!(names(&ed).contains(&"added".to_owned()));
    let entries = ed.view().dired_entries(ed.current_buffer());
    assert!(entries.contains(&("docs".to_owned(), '*')));
    assert_eq!(at_point(&ed).as_deref(), Some("docs"));
    // `Y` copies the names.
    keys(&mut ed, "Y");
    assert_eq!(ed.kill_ring().last().map(String::as_str), Some("docs"));
}

/// Whether `path` is a directory of `fs`.
trait IsDir {
    fn metadata_is_dir(&self, path: &str) -> bool;
}

impl IsDir for MemFs {
    fn metadata_is_dir(&self, path: &str) -> bool {
        use edom_core::FileSystem;
        self.metadata(Path::new(path))
            .is_ok_and(|m| m.kind == edom_core::fs::FileKind::Dir)
    }
}

// spec: packages/dired#R26
#[test]
fn emacs_keys_when_evil_is_off() {
    let (mut ed, fs) = editor();
    ed.set_evil(false);
    assert_eq!(keys(&mut ed, "C-x C-j"), ran("dired-jump"));
    assert_eq!(keys(&mut ed, "n"), ran("dired-next-line"));
    assert_eq!(at_point(&ed).as_deref(), Some("src"));
    keys(&mut ed, "p p");
    assert_eq!(at_point(&ed).as_deref(), Some("docs"));
    keys(&mut ed, "m");
    assert_eq!(at_point(&ed).as_deref(), Some("notes.txt"));
    let found = ed.describe_key(&"m".parse().unwrap()).unwrap();
    assert_eq!(found.layer, DIRED_EMACS_LAYER);
    fs.add_file("/home/me/proj/zzz", "");
    assert_eq!(keys(&mut ed, "g"), ran("revert-buffer"));
    assert_eq!(names(&ed).last().map(String::as_str), Some("zzz"));
    keys(&mut ed, "^");
    assert_eq!(at_point(&ed).as_deref(), Some("proj"));
}

// spec: packages/dired#R25
#[test]
fn a_dired_buffer_comes_back_with_the_session() {
    let (mut ed, fs) = editor();
    keys(&mut ed, "SPC d");
    let session = ed.session();
    let saved = &session.workspaces[0].buffers;
    assert!(saved
        .iter()
        .any(|b| b.content == SavedContent::Directory("/home/me/proj".to_owned())));
    let text = session.to_text();
    assert!(text.contains("(directory \"/home/me/proj\")"), "{text}");
    let read = edom_core::SavedSession::from_text(&text).unwrap();
    assert_eq!(read, session);

    let mut again = example_config::editor_with(crate::packages());
    again.set_file_system(fs.clone());
    fs.add_file("/home/me/proj/later", "");
    let notes = again.restore_session(&read);
    assert!(notes.is_empty(), "{notes:?}");
    let id = again.current_buffer();
    assert_eq!(
        again.api().dired_directory(id),
        Some(Path::new("/home/me/proj"))
    );
    assert!(again
        .api()
        .dired_entries(id)
        .iter()
        .any(|(name, _)| name == "later"));
}

// ----- the real file system --------------------------------------------------------------------

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("edom-dired-test-{}-{n}-{tag}", std::process::id()));
        std::fs::create_dir(&path).expect("a fresh temporary directory");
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

// spec: packages/dired#R4, packages/dired#R16, packages/dired#R18, packages/dired#R19
// spec: packages/dired#R43
#[cfg(unix)]
#[test]
fn on_the_real_file_system_links_are_removed_not_followed() {
    let dir = TempDir::new("links");
    let outside = TempDir::new("outside");
    std::fs::write(outside.path("keep"), "kept").unwrap();
    std::fs::create_dir(dir.path("tree")).unwrap();
    std::fs::write(dir.path("tree/file"), "f").unwrap();
    std::os::unix::fs::symlink(&outside.0, dir.path("tree/link")).unwrap();
    std::os::unix::fs::symlink(outside.path("keep"), dir.path("filelink")).unwrap();

    let mut ed = example_config::editor_with(crate::packages());
    ed.set_evil(true);
    ed.api().dired(&dir.0).unwrap();
    assert_eq!(names(&ed), [".", "..", "filelink", "tree"]);
    assert!(ed.text().contains("l"), "a link is shown as one");
    let line = ed
        .text()
        .lines()
        .find(|l| l.ends_with("filelink"))
        .unwrap()
        .to_owned();
    assert!(line.starts_with("  l"), "{line}");

    // Copying a directory makes its links again as links, a link to a directory included
    // (R43): what they point to is not copied.
    goto(&mut ed, "tree");
    keys(&mut ed, "C");
    answer(&mut ed, "copy");
    assert_eq!(std::fs::read(dir.path("copy/file")).unwrap(), b"f");
    assert!(std::fs::symlink_metadata(dir.path("copy/link"))
        .unwrap()
        .file_type()
        .is_symlink());

    // Deleting removes the links, never what they point to.
    goto(&mut ed, "tree");
    keys(&mut ed, "m");
    goto(&mut ed, "filelink");
    keys(&mut ed, "m");
    goto(&mut ed, "copy");
    keys(&mut ed, "m");
    keys(&mut ed, "D");
    assert_eq!(prompt(&ed), "Delete 3 files, recursively? (yes or no) ");
    answer(&mut ed, "yes");
    assert_eq!(names(&ed), [".", ".."]);
    assert_eq!(std::fs::read(outside.path("keep")).unwrap(), b"kept");

    // A copy over a file replaces it; a rename moves it.
    std::fs::write(dir.path("a"), "a").unwrap();
    std::fs::write(dir.path("b"), "b").unwrap();
    keys(&mut ed, "g r");
    goto(&mut ed, "a");
    keys(&mut ed, "C");
    answer(&mut ed, "b");
    answer(&mut ed, "yes");
    assert_eq!(std::fs::read(dir.path("b")).unwrap(), b"a");
    goto(&mut ed, "a");
    keys(&mut ed, "R");
    answer(&mut ed, "c");
    assert!(!dir.path("a").exists());
    assert_eq!(std::fs::read(dir.path("c")).unwrap(), b"a");
}

// spec: packages/dired#R5, packages/dired#R8
#[test]
fn times_are_written_as_ls_lisp_writes_them() {
    let (mut ed, fs) = editor();
    keys(&mut ed, "SPC d");
    let first = |ed: &Editor| ed.text().lines().nth(1).unwrap().to_owned();
    // More than half a year ago: the date and no time of day.
    fs.set_modified(Some(NOW - 200 * 86_400));
    keys(&mut ed, "g r");
    assert_eq!(first(&ed), "  drwxr-xr-x  2 me staff  0 2023-04-28  .");
    // In the C locale, the traditional forms.
    ed.api().set_dired_time_format(utc, false);
    keys(&mut ed, "g r");
    assert_eq!(first(&ed), "  drwxr-xr-x  2 me staff  0 Apr 28  2023 .");
    fs.set_modified(Some(NOW - 60));
    keys(&mut ed, "g r");
    assert_eq!(first(&ed), "  drwxr-xr-x  2 me staff  0 Nov 14 22:12 .");
    // No time at all: what ls-lisp writes when it cannot format one.
    fs.set_modified(None);
    keys(&mut ed, "g r");
    assert_eq!(first(&ed), "  drwxr-xr-x  2 me staff  0 Unk  0  0000 .");
    // Point stays on the name, wherever the name starts.
    goto(&mut ed, "notes.txt");
    let leaf = ed.buffer(ed.current_buffer()).unwrap();
    assert_eq!(
        leaf.point() - leaf.line_start(leaf.line_of(leaf.point())),
        41
    );
}

/// What answering the prompt with `text` said: its failure, or the echo area.
fn refusal(ed: &mut Editor, text: &str) -> String {
    match answer(ed, text) {
        KeyOutcome::Failed { error, .. } => error.message,
        _ => ed.message().unwrap_or_default().to_owned(),
    }
}

// spec: packages/dired#R31
#[test]
fn a_directory_is_not_copied_or_moved_into_itself() {
    let (mut ed, fs) = editor();
    keys(&mut ed, "SPC d");
    goto(&mut ed, "src");
    keys(&mut ed, "C");
    assert_eq!(
        refusal(&mut ed, "src/inner"),
        "Cannot copy ~/proj/src into its own subdirectory"
    );
    keys(&mut ed, "R");
    assert_eq!(
        refusal(&mut ed, "src/inner"),
        "Cannot move ~/proj/src into its own subdirectory"
    );
    // Into itself when the target is a directory that exists: src/src.
    keys(&mut ed, "C");
    assert_eq!(
        refusal(&mut ed, "src"),
        "Cannot copy ~/proj/src into its own subdirectory"
    );
    // Nothing was created or moved.
    let mut under: Vec<PathBuf> = fs
        .files()
        .into_iter()
        .filter(|p| p.starts_with("/home/me/proj/src"))
        .collect();
    under.sort();
    assert_eq!(
        under,
        [
            PathBuf::from("/home/me/proj/src/lib.rs"),
            PathBuf::from("/home/me/proj/src/main.rs")
        ]
    );
}

// spec: packages/dired#R32
#[test]
fn a_name_with_a_newline_or_a_format_character_takes_one_line_escaped() {
    let (mut ed, fs) = editor();
    fs.add_file("/home/me/proj/a\nb", "x");
    fs.add_file("/home/me/proj/x\u{202E}txt.exe", "x");
    fs.add_file("/home/me/proj/back\\slash", "x");
    keys(&mut ed, "SPC d");
    let text = ed.text();
    assert_eq!(text.lines().count(), names(&ed).len() + 1, "{text}");
    assert!(text.lines().any(|l| l.ends_with(" a\\012b")), "{text}");
    assert!(
        text.lines()
            .any(|l| l.ends_with(" x\\342\\200\\256txt.exe")),
        "{text}"
    );
    assert!(
        text.lines().any(|l| l.ends_with(" back\\\\slash")),
        "{text}"
    );
    // Each entry is acted on from the line that shows it.
    goto(&mut ed, "docs");
    let line = ed.buffer(ed.current_buffer()).unwrap().line_of(ed.point());
    assert!(text.lines().nth(line).unwrap().ends_with(" docs"), "{text}");
}

/// A directory whose path holds a line break has a header of one line: each line below it
/// is the entry point is said to be on, and a deletion's question names it escaped.
// spec: packages/dired#R40, packages/dired#R41
#[test]
fn a_directory_with_a_line_break_in_its_path_keeps_its_lines() {
    let (mut ed, fs) = editor();
    fs.add_file("/home/me/proj/a\nb/first", "1");
    fs.add_file("/home/me/proj/a\nb/second", "2");
    let id = ed
        .api()
        .dired(std::path::Path::new("/home/me/proj/a\nb"))
        .unwrap();
    ed.switch_to_buffer(id).unwrap();
    let text = ed.text();
    assert!(text.starts_with("  ~/proj/a\\012b:\n"), "{text:?}");
    let lines: Vec<&str> = text.lines().collect();
    for (i, (name, _)) in ed.view().dired_entries(id).into_iter().enumerate() {
        assert!(lines[i + 1].ends_with(&format!(" {name}")), "{text}");
    }
    goto(&mut ed, "second");
    keys(&mut ed, "D");
    assert_eq!(prompt(&ed), "Delete second? (yes or no) ");
}

/// The same file under another spelling (case on APFS, or through a link to its
/// directory) is the file itself: a copy onto it is refused before anything is removed,
/// and a rename to it renames, a directory included (R45).
// spec: packages/dired#R45
#[cfg(unix)]
#[test]
fn a_file_under_another_spelling_is_the_file_itself() {
    let dir = TempDir::new("spelling");
    std::fs::write(dir.path("foo"), "the only copy").unwrap();
    std::os::unix::fs::symlink(&dir.0, dir.path("alias")).unwrap();
    let mut ed = example_config::editor_with(crate::packages());
    ed.set_evil(true);
    ed.api().dired(&dir.0).unwrap();

    // Through the link: the copy is refused and the file stays.
    goto(&mut ed, "foo");
    keys(&mut ed, "C");
    assert_eq!(refusal(&mut ed, "alias/foo"), "Cannot copy foo onto itself");
    assert_eq!(std::fs::read(dir.path("foo")).unwrap(), b"the only copy");

    // Only where the volume ignores case (APFS's default): the case-only spellings.
    std::fs::write(dir.path("probe"), "").unwrap();
    let insensitive = dir.path("PROBE").exists();
    std::fs::remove_file(dir.path("probe")).unwrap();
    if !insensitive {
        return;
    }
    keys(&mut ed, "g r");
    goto(&mut ed, "foo");
    keys(&mut ed, "C");
    assert_eq!(refusal(&mut ed, "Foo"), "Cannot copy foo onto itself");
    assert_eq!(std::fs::read(dir.path("foo")).unwrap(), b"the only copy");
    // A rename changes how the name is written, without the overwrite question.
    goto(&mut ed, "foo");
    keys(&mut ed, "R");
    type_str(&mut ed, "Foo");
    // The typed name, not the candidate `foo` that matches it whatever its case.
    keys(&mut ed, "M-RET");
    assert!(
        ed.minibuffer().is_none(),
        "no question: {:?}",
        ed.minibuffer().map(|m| m.prompt().to_owned())
    );
    let names_on_disk: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names_on_disk.contains(&"Foo".to_owned()),
        "{names_on_disk:?}"
    );
    assert_eq!(std::fs::read(dir.path("Foo")).unwrap(), b"the only copy");
    // A directory too: not a move into itself.
    std::fs::create_dir(dir.path("docs")).unwrap();
    keys(&mut ed, "g r");
    goto(&mut ed, "docs");
    keys(&mut ed, "R");
    type_str(&mut ed, "Docs");
    keys(&mut ed, "M-RET");
    let names_on_disk: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names_on_disk.contains(&"Docs".to_owned()),
        "{names_on_disk:?}"
    );
}

/// Call the registry's function `name` with `args` through `Ed::call`, as another package
/// would, and return what it answered.
fn call(
    ed: &mut Editor,
    name: &str,
    args: Vec<edom_core::Value>,
) -> Result<edom_core::Value, String> {
    let answer = Arc::new(std::sync::Mutex::new(None));
    let keep = answer.clone();
    ed.api().call(name, args, move |_, value| {
        *keep.lock().unwrap() = Some(value.map_err(|e| e.message));
    });
    let value = answer.lock().unwrap().take();
    value.expect("a native function answers at once")
}

fn strs(names: &[&str]) -> edom_core::Value {
    edom_core::Value::List(
        names
            .iter()
            .map(|n| edom_core::Value::Str((*n).to_owned()))
            .collect(),
    )
}

// spec: packages/dired#R46, packages/dired#R48
#[test]
fn dired_get_marked_files_gives_the_marked_or_the_file_at_point() {
    let (mut ed, _fs) = editor();
    use edom_core::Value;
    assert_eq!(
        call(&mut ed, "dired-get-marked-files", vec![]),
        Err("Not a dired buffer".to_owned())
    );
    keys(&mut ed, "SPC d");
    // None marked: the file on point's line.
    assert_eq!(
        call(&mut ed, "dired-get-marked-files", vec![]),
        Ok(strs(&["/home/me/proj/notes.txt"]))
    );
    goto(&mut ed, "src");
    keys(&mut ed, "m");
    goto(&mut ed, "Makefile");
    keys(&mut ed, "m");
    // In the listing's order, not the order marked; flagged ones are not marked.
    goto(&mut ed, ".hidden");
    keys(&mut ed, "d");
    assert_eq!(
        call(&mut ed, "dired-get-marked-files", vec![]),
        Ok(strs(&["/home/me/proj/Makefile", "/home/me/proj/src"]))
    );
    assert_eq!(
        call(&mut ed, "dired-get-marked-files", vec![Value::Bool(true)]),
        Ok(strs(&["Makefile", "src"]))
    );
    // Nothing marked and point on `.`: nothing.
    keys(&mut ed, "U");
    goto(&mut ed, ".");
    assert_eq!(
        call(&mut ed, "dired-get-marked-files", vec![]),
        Ok(Value::nil())
    );
    // An argument of dired's this package does not take is refused, not ignored.
    assert!(call(
        &mut ed,
        "dired-get-marked-files",
        vec![Value::nil(), Value::Int(2)]
    )
    .is_err());
}

// spec: packages/dired#R47, packages/dired#R48
#[test]
fn dired_get_filename_and_current_directory_read_the_line_and_listing() {
    let (mut ed, _fs) = editor();
    use edom_core::Value;
    keys(&mut ed, "SPC d");
    assert_eq!(
        call(&mut ed, "dired-get-filename", vec![]),
        Ok(Value::Str("/home/me/proj/notes.txt".into()))
    );
    assert_eq!(
        call(&mut ed, "dired-get-filename", vec![Value::Bool(true)]),
        Ok(Value::Str("notes.txt".into()))
    );
    assert_eq!(
        call(&mut ed, "dired-current-directory", vec![]),
        Ok(Value::Str("/home/me/proj/".into()))
    );
    goto(&mut ed, "..");
    assert_eq!(
        call(&mut ed, "dired-get-filename", vec![]),
        Err("Cannot operate on `.' or `..'".to_owned())
    );
    assert_eq!(
        call(
            &mut ed,
            "dired-get-filename",
            vec![Value::Bool(true), Value::Bool(true)]
        ),
        Ok(Value::Str("..".into()))
    );
    // The header line shows no file.
    keys(&mut ed, "g g");
    assert_eq!(
        call(&mut ed, "dired-get-filename", vec![]),
        Ok(Value::nil())
    );
    // Another package's code reaches them through the registry as dired's.
    let info = ed.function_info("dired-get-filename").unwrap();
    assert_eq!(
        info.owner,
        edom_core::FunctionOwner::Native("edom-dired".to_owned())
    );
}
