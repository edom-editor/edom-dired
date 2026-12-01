//! Directory buffers: dired (docs/design/decisions/dired.md), a package over the package API
//! (decision 0039). It was `core/src/dired.rs`.
//!
//! A dired buffer is a read-only text buffer whose text the editor writes from a
//! [`Listing`]: a directory's entries and their marks. Writing it is not a transaction, like
//! loading a file. The keys are evil-collection's (`dired/normal`) and dired mode's
//! (`dired/emacs`), in layers that apply wherever the focus is in a dired buffer. File
//! operations go through the editor's file access and are `external` commands; deleting,
//! and renaming or copying over a file, ask first.
//!
//! The core knows directory buffers only through hooks: find-file on a directory and a
//! session's directory buffer ([`service::OpenDirectory`]), the directory a buffer shows
//! ([`service::Directory`]), `revert-buffer` ([`service::Revert`]) and commands that change files
//! ([`event::FilesChanged`]).

mod functions;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use edom_api::fs::FileKind;
use edom_api::here;
use edom_api::package::{event, service, MajorMode, Manifest, NativePackage, SPECIAL_MODE};
use edom_api::Command;
use edom_api::{
    AfterPrompt, BufferId, Ed, Effect, Invocation, LocalTime, NodeId, PathCompletion, Prompt,
    Value, WireError, BAD_INPUT, FILE_ERROR, GLOBAL_LAYER, NODE_PRECEDENCE,
};

/// The package's name: its principal, and the prefix of its settings (decision 0182).
pub const PACKAGE: &str = "edom-dired";

/// The layer of dired buffers, in every input state.
pub const DIRED_LAYER: &str = "dired";

/// The major mode of dired buffers.
pub const DIRED_MODE: &str = "dired-mode";
/// The dired layer of evil's normal state: evil-collection's keys.
pub const DIRED_NORMAL_LAYER: &str = "dired/normal";
/// The dired layer when evil is off: dired mode's keys.
pub const DIRED_EMACS_LAYER: &str = "dired/emacs";
/// Error kind of a dired command used outside a dired buffer.
pub const NOT_DIRED: &str = "not-dired";
/// A directory with more entries than this is listed up to it, and says so.
pub const DIRED_MAX_ENTRIES: usize = 100_000;

/// The mark that flags an entry for deletion.
const FLAG: char = 'D';
/// The mark of a marked entry.
const MARK: char = '*';

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    kind: FileKind,
    link: bool,
    size: u64,
    mode: Option<u32>,
    /// The number of names the file has.
    links: Option<u64>,
    /// The owner and group as `ls -l` shows them: a name, or the id if it has none.
    user: String,
    group: String,
    /// The modification time, in seconds since the Unix epoch.
    modified: Option<i64>,
    /// ' ', [`MARK`] or [`FLAG`].
    mark: char,
}

impl Entry {
    fn is_dot(&self) -> bool {
        self.name == "." || self.name == ".."
    }

    fn is_dir(&self) -> bool {
        self.kind == FileKind::Dir
    }
}

/// What a dired buffer shows.
#[derive(Debug, Clone)]
struct Listing {
    dir: PathBuf,
    entries: Vec<Entry>,
    /// Where the name starts on each entry's line.
    name_columns: Vec<usize>,
    /// More entries than [`DIRED_MAX_ENTRIES`] were there.
    truncated: bool,
}

/// How a listing writes modification times, as ls-lisp's `ls-lisp-format-time` does.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TimeFormat {
    /// Seconds since the Unix epoch to the local date and time.
    pub(crate) local: fn(i64) -> Option<LocalTime>,
    /// ls-lisp's choice by locale: in a locale other than C or POSIX the ISO-style
    /// `11-15 10:00` and `2024-03-01`, which line up whatever the language; in C and POSIX
    /// the traditional `Nov 15 10:00` and `Mar  1  2024`.
    pub(crate) iso: bool,
}

impl TimeFormat {
    /// The local time zone of the C library, and the locale of the environment as ls-lisp
    /// reads it: the first of `LC_ALL`, `LC_TIME` and `LANG` that is set.
    fn from_environment() -> TimeFormat {
        let locale = ["LC_ALL", "LC_TIME", "LANG"]
            .iter()
            .find_map(|name| std::env::var(name).ok());
        TimeFormat {
            local: edom_api::local_time,
            iso: iso_style(locale.as_deref()),
        }
    }
}

/// ls-lisp's choice of style for the locale that is set first, if any: ISO unless it is `C`
/// or `POSIX`, traditional when none is set.
fn iso_style(locale: Option<&str>) -> bool {
    locale.is_some_and(|l| l != "C" && l != "POSIX")
}

/// The dired buffers: the package's state.
#[derive(Debug, Default)]
pub(crate) struct DiredState {
    buffers: HashMap<BufferId, Listing>,
    /// How times are written; from the environment until [`Ed::set_dired_time_format`].
    time: Option<TimeFormat>,
}

/// `ls -l`'s permission string: the kind and `rwx` three times.
fn mode_string(kind: FileKind, link: bool, mode: Option<u32>) -> String {
    let first = match (link, kind) {
        (true, _) => 'l',
        (false, FileKind::Dir) => 'd',
        (false, FileKind::File) => '-',
        (false, FileKind::Other) => '?',
    };
    let Some(mode) = mode else {
        return format!("{first}?????????");
    };
    let mut out = String::from(first);
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 7;
        out.push(if bits & 4 != 0 { 'r' } else { '-' });
        out.push(if bits & 2 != 0 { 'w' } else { '-' });
        out.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    out
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Half a Gregorian year in seconds: a time at most this far in the past is recent and
/// shown with its time of day, as `ls` decides (the constant of `ls-lisp-format-time`).
const RECENT: i64 = 15_778_476;

/// A modification time as ls-lisp writes it, `now` being the present.
fn time_string(modified: Option<i64>, now: i64, format: TimeFormat) -> String {
    // What ls-lisp writes when the time cannot be formatted.
    const UNKNOWN: &str = "Unk  0  0000";
    let Some(secs) = modified else {
        return UNKNOWN.to_owned();
    };
    let Some(t) = (format.local)(secs) else {
        return UNKNOWN.to_owned();
    };
    let ago = now - secs;
    let recent = (0..=RECENT).contains(&ago);
    let month = MONTHS
        .get(usize::from(t.month).wrapping_sub(1))
        .copied()
        .unwrap_or("Unk");
    match (format.iso, recent) {
        (true, true) => format!("{:02}-{:02} {:02}:{:02}", t.month, t.day, t.hour, t.minute),
        (true, false) => format!("{:04}-{:02}-{:02} ", t.year, t.month, t.day),
        (false, true) => format!("{month} {:>2} {:02}:{:02}", t.day, t.hour, t.minute),
        (false, false) => format!("{month} {:>2}  {}", t.day, t.year),
    }
}

impl Listing {
    /// The text of the buffer: the directory, then a line per entry in ls-lisp's long
    /// format with `-al` (`ls-lisp-verbosity` `(links uid gid modes)`), each indented by
    /// the mark column, as dired inserts it. The text ends with a newline, as dired's does.
    fn text(&mut self, shown_dir: &str, now: i64, format: TimeFormat) -> String {
        let width = |of: &dyn Fn(&Entry) -> usize| self.entries.iter().map(of).max().unwrap_or(1);
        let size_width = width(&|e| e.size.to_string().len());
        let user_width = width(&|e| e.user.chars().count());
        let group_width = width(&|e| e.group.chars().count());
        // Escaped as names are, so that the header is one line and entry i stays on line
        // i + 1 (R40).
        let mut out = format!("  {}:\n", escaped_name(shown_dir));
        self.name_columns.clear();
        for entry in &self.entries {
            let links = entry
                .links
                .map_or_else(|| "?".to_owned(), |n| n.to_string());
            let head = format!(
                "{} {}{links:>3} {:<user_width$} {:<group_width$} {:>size_width$} {} ",
                entry.mark,
                mode_string(entry.kind, entry.link, entry.mode),
                entry.user,
                entry.group,
                entry.size,
                time_string(entry.modified, now, format),
            );
            self.name_columns.push(head.chars().count());
            out.push_str(&head);
            out.push_str(&escaped_name(&entry.name));
            out.push('\n');
        }
        if self.truncated {
            out.push_str(&format!(
                "  (only the first {DIRED_MAX_ENTRIES} entries are listed)\n"
            ));
        }
        out
    }

    /// Where the name starts on line `line` of the buffer (0 off the entries).
    fn name_column(&self, line: usize) -> usize {
        self.entry_at_line(line)
            .and_then(|index| self.name_columns.get(index))
            .copied()
            .unwrap_or(0)
    }

    /// The entry on line `line` of the buffer.
    fn entry_at_line(&self, line: usize) -> Option<usize> {
        let index = line.checked_sub(1)?;
        (index < self.entries.len()).then_some(index)
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.name == name)
    }
}

/// Whether `c` changes how the text around it is shown without being seen itself: the
/// bidirectional controls and the other format characters of SEC-0087 (as the core's
/// `unicode::hides_text`, which the package API does not export).
fn hides_text(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{061C}' | '\u{070F}' | '\u{180E}'
        | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{206F}'
        | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}'
        | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

/// `name` as the listing writes it, on one line and looking like no other name (R32): a
/// control character (C0, DEL, C1) or a format character each UTF-8 byte as `\NNN` (three
/// octal digits, as `ls -b`), and `\` as `\\`.
pub fn escaped_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c == '\\' {
            out.push_str("\\\\");
        } else if c.is_control() || hides_text(c) {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                out.push_str(&format!("\\{byte:03o}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `path` with its links resolved, as far as it exists: the longest part of it that does is
/// resolved, and the rest joined on.
fn resolved(ed: &Ed<'_>, path: &Path) -> PathBuf {
    let files = ed.files();
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        if let Ok(mut out) = files.canonicalize(at) {
            for name in rest.iter().rev() {
                out.push(name);
            }
            return out;
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                at = parent;
            }
            _ => return path.to_owned(),
        }
    }
}

/// R31: the error for the first pair that copies or moves a directory to itself or to a
/// path below it, before anything is created.
/// Whether `to` is the file `from` is, whatever its spelling: on APFS `Foo` and `foo`, or a
/// name typed NFC and stored NFD, name one file, and so does a path through a link to its
/// directory (R45). Decided by the file system's resolved paths of both, `to` existing.
fn same_file(ed: &Ed<'_>, from: &Path, to: &Path) -> bool {
    if from == to {
        return true;
    }
    let files = ed.files();
    if files.metadata(to).is_err() && !files.is_symlink(to) {
        return false;
    }
    match (files.canonicalize(from), files.canonicalize(to)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// A copy of a file onto itself is refused before anything is asked or removed (R45).
fn onto_itself(ed: &Ed<'_>, pairs: &[(PathBuf, PathBuf)], copy: bool) -> Option<WireError> {
    if !copy {
        return None;
    }
    pairs
        .iter()
        .find(|(from, to)| same_file(ed, from, to))
        .map(|(from, _)| {
            let name = from
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            WireError::new(FILE_ERROR, format!("Cannot copy {name} onto itself"))
        })
}

fn into_itself(ed: &Ed<'_>, pairs: &[(PathBuf, PathBuf)], copy: bool) -> Option<WireError> {
    if let Some(error) = onto_itself(ed, pairs, copy) {
        return Some(error);
    }
    for (from, to) in pairs {
        // The same file under another spelling is a rename of how it is written (R45).
        if same_file(ed, from, to) {
            continue;
        }
        // A link is moved as itself; copied, it is what it points to (R35).
        if !copy && ed.files().is_symlink(from) {
            continue;
        }
        let is_dir = ed
            .files()
            .metadata(from)
            .is_ok_and(|m| m.kind == FileKind::Dir);
        if !is_dir {
            continue;
        }
        if resolved(ed, to).starts_with(resolved(ed, from)) {
            return Some(WireError::new(
                FILE_ERROR,
                format!(
                    "Cannot {} {} into its own subdirectory",
                    if copy { "copy" } else { "move" },
                    ed.abbreviate_path(from)
                ),
            ));
        }
    }
    None
}

fn not_dired() -> WireError {
    WireError::new(NOT_DIRED, "Not a dired buffer")
}

fn file_error(error: &edom_api::fs::FsError) -> WireError {
    WireError::new(FILE_ERROR, error.message.clone())
}

/// "foo" or "3 files".
fn describe(names: &[String]) -> String {
    match names {
        // As R32 writes a name: no line break or override in the question (R41).
        [one] => escaped_name(one),
        many => format!("{} files", many.len()),
    }
}

/// What the package adds to the editor: dired buffers, their directories and entries.
pub trait Dired {
    /// Whether `buffer` is a dired buffer.
    fn is_dired(&self, buffer: BufferId) -> bool;
    /// How dired listings write modification times: `local` turns seconds since the Unix
    /// epoch into the local date and time, and `iso` chooses ls-lisp's ISO-style times
    /// (`11-15 10:00`, `2024-03-01`) over the traditional ones (`Nov 15 10:00`,
    /// `Mar  1  2024`). By default the C library's time zone, and ISO style when one of
    /// `LC_ALL`, `LC_TIME` and `LANG` is set and the first that is set is neither `C` nor
    /// `POSIX`, as in ls-lisp; traditional when none is set. For tests, which need a fixed
    /// time zone and style.
    fn set_dired_time_format(&mut self, local: fn(i64) -> Option<LocalTime>, iso: bool);
    /// The directory a dired buffer shows.
    fn dired_directory(&self, buffer: BufferId) -> Option<&Path>;
    /// The names a dired buffer lists with their marks (`' '`, `'*'`, `'D'`), in order.
    fn dired_entries(&self, buffer: BufferId) -> Vec<(String, char)>;
    /// The name of the entry at point in a dired buffer.
    fn dired_entry_at_point(&self, buffer: BufferId) -> Option<String>;
    /// Read the directory of a dired buffer again. Marks stay on the entries still there;
    /// point stays on the same name.
    fn dired_refresh(&mut self, buffer: BufferId) -> Result<(), WireError>;
    /// Refresh every dired buffer. One whose directory has gone is left as it was.
    fn dired_refresh_all(&mut self);
    /// Show the directory `dir` in a dired buffer and make it current. A relative path is
    /// relative to the working directory.
    fn dired(&mut self, dir: impl AsRef<Path>) -> Result<BufferId, WireError>;
}

impl Dired for Ed<'_> {
    fn is_dired(&self, buffer: BufferId) -> bool {
        dired_ref(self).buffers.contains_key(&buffer)
    }

    fn set_dired_time_format(&mut self, local: fn(i64) -> Option<LocalTime>, iso: bool) {
        dired_mut(self).time = Some(TimeFormat { local, iso });
    }

    fn dired_directory(&self, buffer: BufferId) -> Option<&Path> {
        dired_ref(self)
            .buffers
            .get(&buffer)
            .map(|l| l.dir.as_path())
    }

    fn dired_entries(&self, buffer: BufferId) -> Vec<(String, char)> {
        dired_ref(self)
            .buffers
            .get(&buffer)
            .map_or_else(Vec::new, |l| {
                l.entries.iter().map(|e| (e.name.clone(), e.mark)).collect()
            })
    }

    fn dired_entry_at_point(&self, buffer: BufferId) -> Option<String> {
        let listing = dired_ref(self).buffers.get(&buffer)?;
        let leaf = self.buffer(buffer)?;
        let index = listing.entry_at_line(leaf.line_of(leaf.point()))?;
        Some(listing.entries[index].name.clone())
    }

    fn dired_refresh(&mut self, buffer: BufferId) -> Result<(), WireError> {
        let at = self.dired_entry_at_point(buffer);
        let old = dired_ref(self).buffers.get(&buffer).ok_or_else(not_dired)?;
        let dir = old.dir.clone();
        let marks: HashMap<String, char> = old
            .entries
            .iter()
            .filter(|e| e.mark != ' ')
            .map(|e| (e.name.clone(), e.mark))
            .collect();
        let mut listing = read_listing(self, &dir)?;
        for entry in &mut listing.entries {
            if let Some(mark) = marks.get(&entry.name) {
                entry.mark = *mark;
            }
        }
        dired_mut(self).buffers.insert(buffer, listing);
        dired_render(self, buffer, at.as_deref());
        Ok(())
    }

    fn dired_refresh_all(&mut self) {
        let mut buffers: Vec<BufferId> = dired_ref(self).buffers.keys().copied().collect();
        buffers.sort_unstable();
        for buffer in buffers {
            let _ = self.dired_refresh(buffer);
        }
    }

    fn dired(&mut self, dir: impl AsRef<Path>) -> Result<BufferId, WireError> {
        // A directory on a host is listed over its connection (remote-files R83).
        let typed = dir.as_ref().to_string_lossy().into_owned();
        let here = self.default_directory(self.current_buffer());
        let local = match self.expand_file_name(&typed, &here)? {
            remote @ edom_api::FileName::Remote(_) => {
                return self.open_directory(Path::new(&remote.to_string()));
            }
            edom_api::FileName::Local(path) => path,
        };
        let dir = local;
        let dir = self.files().canonicalize(&dir).unwrap_or(dir);
        match self.files().metadata(&dir) {
            Ok(m) if m.kind == FileKind::Dir => {}
            Ok(_) => {
                return Err(WireError::new(
                    FILE_ERROR,
                    format!("{} is not a directory", self.abbreviate_path(&dir)),
                ));
            }
            Err(error) => return Err(file_error(&error)),
        }
        let id = dired_buffer_in(self, self.current_workspace(), &dir)?;
        self.switch_to_buffer(id)?;
        Ok(id)
    }
}

fn count(inv: &Invocation) -> i64 {
    inv.prefix_arg.unwrap_or(1)
}

fn require_dired(ed: &Ed, buffer: BufferId) -> Result<(), WireError> {
    if ed.is_dired(buffer) {
        Ok(())
    } else {
        Err(not_dired())
    }
}

/// The package (decision 0039): registered by every session through `edom-packages`.
pub fn package() -> NativePackage {
    NativePackage {
        manifest: || {
            let mut m = Manifest::new(
                PACKAGE,
                env!("CARGO_PKG_VERSION"),
                "Directory buffers: list, mark, open, delete, rename and copy files (dired)",
            );
            // The directories it is asked to list and the files acted on there.
            m = m.power(edom_api::package::Power::file(
                "/",
                edom_api::package::Access::Write,
            ));
            m = m.power(edom_api::package::Power::service("directory"));
            m = m.power(edom_api::package::Power::service("focus-layer"));
            m = m.power(edom_api::package::Power::service("mode-line-click"));
            m = m.power(edom_api::package::Power::service("open-directory"));
            m = m.power(edom_api::package::Power::service("revert"));
            // Named edom-dired since decision 0182; the old name works for one version.
            m.formerly = Some("dired");
            // dired.el's functions it defines (edom decision 0197).
            m.provides = vec![edom_api::package::Feature::new("dired").functions(&[
                "dired-get-marked-files",
                "dired-get-filename",
                "dired-current-directory",
            ])];
            m
        },
        enable,
        disable: None,
        on_set: None,
    }
}

/// Define the dired layers and commands and their keys, and the hooks through which the
/// core opens, reverts and refreshes directory buffers.
fn enable(ed: &mut Ed) -> Result<(), WireError> {
    use Effect::{External, Local};
    // A click on the mode line's directory lists it, as dired-jump (decision 0150).
    ed.provide::<service::ModeLineClick>(|_, _, part| {
        (part == "dir").then(|| ("dired-jump".to_owned(), None))
    })?;
    const N: &str = DIRED_NORMAL_LAYER;
    const E: &str = DIRED_EMACS_LAYER;

    for layer in [DIRED_LAYER, DIRED_NORMAL_LAYER, DIRED_EMACS_LAYER] {
        ed.define_layer(layer, NODE_PRECEDENCE);
    }
    // Emacs's name of the keymap: `dired-mode-map`, `dired-mode-map/normal` (decision 0125).
    ed.alias_layer("dired-mode-map", DIRED_LAYER);
    // A dired buffer's major mode, a special one as Emacs's is.
    ed.define_major_mode(
        MajorMode::new(
            DIRED_MODE,
            "The mode of dired buffers: a directory's entries, a line each, which keys open, \
             mark and act on.",
            here!(),
        )
        .parent(SPECIAL_MODE)
        .mode_name("Dired"),
    )?;

    ed.define_command(
        Command::new(
            "dired",
            External,
            "Read a directory name in the minibuffer, with completion, and show it in a dired \
             buffer: its entries with their permissions and sizes, which keys there open, mark, \
             delete, rename and copy. Given a directory as an argument, does not ask. Reads the \
             file system.",
            here!(),
        )
        .keys(&[(GLOBAL_LAYER, "C-x d")])
        .run(|ed, inv| match inv.args.first() {
            Some(Value::Str(dir)) => ed.dired(dir).map(|_| ()),
            _ => ed.prompt_for_path("Dired (directory): ", inv.buffer, "dired"),
        }),
    );
    ed.define_command(
        Command::new(
            "dired-jump",
            External,
            "Show the directory of the current buffer's file in dired, with point on the file. \
             In a dired buffer, show its parent directory.",
            here!(),
        )
        .keys(&[(GLOBAL_LAYER, "C-x C-j")])
        .run(|ed, inv| dired_jump(ed, inv.buffer)),
    );
    ed.define_command(
        Command::new(
            "dired-next-line",
            Local,
            "Move to the name of the next entry (with a count, that many).",
            here!(),
        )
        .keys(&[(N, "j"), (E, "n"), (E, "SPC"), (E, "C-n")])
        .run(|ed, inv| dired_move(ed, inv.buffer, count(inv))),
    );
    ed.define_command(
        Command::new(
            "dired-previous-line",
            Local,
            "Move to the name of the previous entry (with a count, that many).",
            here!(),
        )
        .keys(&[(N, "k"), (E, "p"), (E, "DEL"), (E, "C-p")])
        .run(|ed, inv| dired_move(ed, inv.buffer, -count(inv))),
    );
    ed.define_command(
        Command::new(
            "dired-find-file",
            External,
            "Open the entry at point: a directory in dired, a file in a buffer visiting it.",
            here!(),
        )
        .keys(&[(N, "RET"), (N, "g f"), (E, "RET"), (E, "f"), (E, "e")])
        .run(|ed, inv| dired_find_file(ed, inv.buffer)),
    );
    ed.define_command(
        Command::new(
            "dired-up-directory",
            External,
            "Show the parent directory in dired, with point on this one.",
            here!(),
        )
        .keys(&[(N, "-"), (N, "^"), (E, "^")])
        .run(|ed, inv| dired_up(ed, inv.buffer)),
    );
    ed.define_command(
        Command::new(
            "dired-mark",
            Local,
            "Mark the entry at point (with a count, that many) for the commands that act on \
             marked files, and move to the next.",
            here!(),
        )
        .keys(&[(N, "m"), (E, "m")])
        .run(|ed, inv| dired_set_mark(ed, inv.buffer, MARK, count(inv))),
    );
    ed.define_command(
        Command::new(
            "dired-unmark",
            Local,
            "Remove the mark or deletion flag of the entry at point (with a count, that many) and \
             move to the next.",
            here!(),
        )
        .keys(&[(N, "u"), (E, "u")])
        .run(|ed, inv| dired_set_mark(ed, inv.buffer, ' ', count(inv))),
    );
    ed.define_command(
        Command::new(
            "dired-flag-file-deletion",
            Local,
            "Flag the entry at point (with a count, that many) for deletion by \
             dired-do-flagged-delete, and move to the next.",
            here!(),
        )
        .keys(&[(N, "d"), (E, "d")])
        .run(|ed, inv| dired_set_mark(ed, inv.buffer, FLAG, count(inv))),
    );
    ed.define_command(
        Command::new(
            "dired-unmark-all-marks",
            Local,
            "Remove every mark and deletion flag.",
            here!(),
        )
        .keys(&[(N, "U"), (E, "U")])
        .run(|ed, inv| {
            let n = dired_change_all(ed, inv.buffer, |_| ' ')?;
            ed.set_message(format!("{n} marks removed"));
            Ok(())
        }),
    );
    ed.define_command(
        Command::new(
            "dired-toggle-marks",
            Local,
            "Mark the unmarked entries and unmark the marked ones. Deletion flags stay.",
            here!(),
        )
        .keys(&[(N, "t"), (E, "t")])
        .run(|ed, inv| {
            dired_change_all(ed, inv.buffer, |mark| match mark {
                ' ' => MARK,
                MARK => ' ',
                other => other,
            })?;
            Ok(())
        }),
    );
    ed.define_command(
        Command::new(
            "dired-do-flagged-delete",
            External,
            "Delete the entries flagged for deletion, after a yes. A directory that is not empty \
             is deleted with everything in it, which the question says. A link is deleted, not \
             what it points to. This cannot be undone.",
            here!(),
        )
        .keys(&[(N, "x"), (E, "x")])
        .run(|ed, inv| {
            require_dired(ed, inv.buffer)?;
            let flagged: Vec<String> = ed
                .dired_entries(inv.buffer)
                .into_iter()
                .filter(|(_, mark)| *mark == FLAG)
                .map(|(name, _)| name)
                .collect();
            if flagged.is_empty() {
                ed.set_message("(No deletions requested)");
                return Ok(());
            }
            dired_delete_asking(ed, inv.buffer, flagged)
        }),
    );
    ed.define_command(
        Command::new(
            "dired-do-delete",
            External,
            "Delete the marked entries, or the entry at point if none is marked, after a yes. A \
             directory that is not empty is deleted with everything in it, which the question \
             says. This cannot be undone.",
            here!(),
        )
        .keys(&[(N, "D"), (E, "D")])
        .run(|ed, inv| {
            let targets = dired_targets(ed, inv.buffer)?;
            dired_delete_asking(ed, inv.buffer, targets)
        }),
    );
    ed.define_command(
        Command::new(
            "dired-do-rename",
            External,
            "Rename or move the marked entries, or the entry at point: read the target in the \
             minibuffer. One entry may get a new name or go into a directory; several go into a \
             directory. Asks before replacing a file. Buffers visiting a moved file follow it.",
            here!(),
        )
        .keys(&[(N, "R"), (E, "R")])
        .run(|ed, inv| dired_transfer(ed, inv.buffer, false)),
    );
    ed.define_command(
        Command::new(
            "dired-do-copy",
            External,
            "Copy the marked entries, or the entry at point: read the target in the minibuffer, \
             as dired-do-rename does. Directories are copied with everything in them. Asks \
             before replacing a file.",
            here!(),
        )
        .keys(&[(N, "C"), (E, "C")])
        .run(|ed, inv| dired_transfer(ed, inv.buffer, true)),
    );
    ed.define_command(
        Command::new(
            "dired-create-directory",
            External,
            "Read the name of a directory in the minibuffer and create it, with the directories \
             above it that are missing.",
            here!(),
        )
        .keys(&[(N, "+"), (E, "+")])
        .run(|ed, inv| {
            require_dired(ed, inv.buffer)?;
            dired_create_directory(ed, inv.buffer)
        }),
    );
    ed.define_command(
        Command::new(
            "dired-copy-filename-as-kill",
            Local,
            "Put the names of the marked entries, or of the entry at point, on the kill ring, \
             separated by spaces.",
            here!(),
        )
        .keys(&[(N, "Y"), (E, "w")])
        .run(|ed, inv| {
            let names = dired_targets(ed, inv.buffer)?.join(" ");
            ed.set_message(names.clone());
            ed.kill_new(names);
            Ok(())
        }),
    );
    for (layer, key, command) in [
        (N, "q", "quit-window"),
        (E, "q", "quit-window"),
        (N, "g r", "revert-buffer"),
        (E, "g", "revert-buffer"),
    ] {
        ed.keys(layer, &[(key, command)])?;
    }

    ed.provide::<service::FocusLayer>(|ed, base, buffer| {
        (base == DIRED_LAYER).then(|| ed.is_dired(buffer))
    })?;
    ed.add_hook::<event::KillBuffer>(|ed, buffer| {
        if ed.is_dired(buffer) {
            dired_mut(ed).buffers.remove(&buffer);
        }
    })?;
    ed.provide::<service::Directory>(|ed, buffer| ed.dired_directory(buffer).map(Path::to_owned))?;
    ed.provide::<service::OpenDirectory>(|ed, workspace, dir| {
        let dir = ed
            .files()
            .canonicalize(dir)
            .unwrap_or_else(|_| dir.to_owned());
        Some(dired_buffer_in(ed, workspace, &dir))
    })?;
    ed.provide::<service::Revert>(|ed, buffer| {
        ed.is_dired(buffer).then(|| ed.dired_refresh(buffer))
    })?;
    ed.add_hook::<event::FilesChanged>(|ed| ed.dired_refresh_all())?;
    functions::define(ed)
}

fn dired_mut<'e>(ed: &'e mut Ed<'_>) -> &'e mut DiredState {
    ed.package_state_or_default::<DiredState>()
}

fn dired_ref<'e>(ed: &'e Ed<'_>) -> &'e DiredState {
    static NONE: std::sync::OnceLock<DiredState> = std::sync::OnceLock::new();
    ed.package_state::<DiredState>()
        .unwrap_or_else(|| NONE.get_or_init(DiredState::default))
}

pub(crate) fn read_listing(ed: &Ed, dir: &Path) -> Result<Listing, WireError> {
    // The first by name, not the first the file system lists (R7).
    let (found, truncated) = ed
        .files()
        .list_first_by_name(dir, DIRED_MAX_ENTRIES)
        .map_err(|e| file_error(&e))?;
    let names: Vec<String> = found.into_iter().map(|e| e.name).collect();
    let parent = dir.parent().unwrap_or(dir).to_owned();
    let mut entries = Vec::with_capacity(names.len() + 2);
    // Names of owners and groups, looked up once each.
    let mut users: HashMap<u32, String> = HashMap::new();
    let mut groups: HashMap<u32, String> = HashMap::new();
    for (name, path) in [(".", dir.to_owned()), ("..", parent)]
        .into_iter()
        .map(|(n, p)| (n.to_owned(), p))
        .chain(names.into_iter().map(|n| {
            let path = dir.join(&n);
            (n, path)
        }))
    {
        // A link is listed from its own metadata; where it leads is looked up only when
        // it is opened or acted on (R42).
        // spec: packages/dired#R42
        let metadata = if name == "." || name == ".." {
            ed.files().metadata(&path).ok()
        } else {
            ed.files().link_metadata(&path).ok()
        };
        let user = match metadata.and_then(|m| m.uid) {
            Some(uid) => users
                .entry(uid)
                .or_insert_with(|| ed.files().user_name(uid).unwrap_or(uid.to_string()))
                .clone(),
            None => "?".to_owned(),
        };
        let group = match metadata.and_then(|m| m.gid) {
            Some(gid) => groups
                .entry(gid)
                .or_insert_with(|| ed.files().group_name(gid).unwrap_or(gid.to_string()))
                .clone(),
            None => "?".to_owned(),
        };
        entries.push(Entry {
            link: name != "." && name != ".." && ed.files().is_symlink(&path),
            kind: metadata.map_or(FileKind::Other, |m| m.kind),
            size: metadata.map_or(0, |m| m.len),
            mode: metadata.and_then(|m| m.mode),
            links: metadata.and_then(|m| m.links),
            user,
            group,
            modified: metadata.and_then(|m| m.modified),
            name,
            mark: ' ',
        });
    }
    Ok(Listing {
        dir: dir.to_owned(),
        entries,
        name_columns: Vec::new(),
        truncated,
    })
}

/// Write the text of a dired buffer from its listing. Point goes to the name of the
/// entry `focus` names, or stays on its line.
pub(crate) fn dired_render(ed: &mut Ed, buffer: BufferId, focus: Option<&str>) {
    let shown = dired_ref(ed)
        .buffers
        .get(&buffer)
        .map(|l| ed.abbreviate_path(&l.dir))
        .unwrap_or_default();
    let now = i64::try_from(ed.now()).unwrap_or(i64::MAX);
    let format = *dired_mut(ed)
        .time
        .get_or_insert_with(TimeFormat::from_environment);
    let Some(listing) = dired_mut(ed).buffers.get_mut(&buffer) else {
        return;
    };
    let text = listing.text(&shown, now, format);
    let line = focus.and_then(|name| listing.index_of(name)).map(|i| i + 1);
    let count = listing.entries.len();
    let Some(leaf) = ed.buffer(buffer) else {
        return;
    };
    let old_line = leaf.line_of(leaf.point());
    let line = line.unwrap_or(old_line).min(count);
    let column = dired_ref(ed)
        .buffers
        .get(&buffer)
        .map_or(0, |l| l.name_column(line));
    ed.draw_buffer(buffer, |leaf| {
        leaf.replace_all(&text);
        let target = (leaf.line_start(line) + column).min(leaf.line_end(line));
        leaf.set_point(target);
    });
}

/// Redraw the mark column of entry `index`.
pub(crate) fn dired_redraw_mark(ed: &mut Ed, buffer: BufferId, index: usize) {
    let Some(mark) = dired_ref(ed)
        .buffers
        .get(&buffer)
        .and_then(|l| l.entries.get(index))
        .map(|e| e.mark)
    else {
        return;
    };
    ed.draw_buffer(buffer, |leaf| {
        let start = leaf.line_start(index + 1);
        leaf.splice_raw(start, start + 1, mark.encode_utf8(&mut [0; 4]));
    });
}

/// The dired buffer of `dir` in the current workspace, made if there is none, and
/// listed again if there is. It does not become current.
pub(crate) fn dired_buffer_in(
    ed: &mut Ed,
    workspace: NodeId,
    dir: &Path,
) -> Result<BufferId, WireError> {
    let existing = dired_ref(ed)
        .buffers
        .iter()
        .filter(|(id, l)| l.dir == dir && ed.buffer_workspace(**id) == Some(workspace))
        .map(|(id, _)| *id)
        .min();
    if let Some(id) = existing {
        ed.dired_refresh(id)?;
        return Ok(id);
    }
    let listing = read_listing(ed, dir)?;
    let base = dir
        .file_name()
        .map_or_else(|| "/".to_owned(), |n| n.to_string_lossy().into_owned());
    let taken = |name: &str| ed.find_buffer(name).is_some();
    let mut name = base.clone();
    if taken(&name) {
        let parent = dir
            .parent()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        name = format!("{base}<{parent}>");
        if taken(&name) {
            name = edom_api::text::unique_name(&base, taken);
        }
    }

    let id = ed.create_text_node(workspace, &name, "")?;
    ed.set_buffer_read_only(id, true)?;
    let _ = ed.set_major_mode(id, DIRED_MODE);
    dired_mut(ed).buffers.insert(id, listing);
    // Point on the first entry that is neither `.` nor `..`, if there is one.
    let first = dired_ref(ed)
        .buffers
        .get(&id)
        .and_then(|l| l.entries.iter().find(|e| !e.is_dot()).or(l.entries.first()))
        .map(|e| e.name.clone());
    dired_render(ed, id, first.as_deref());
    Ok(id)
}

/// Move point `by` entries and put it on the name.
pub(crate) fn dired_move(ed: &mut Ed, buffer: BufferId, by: i64) -> Result<(), WireError> {
    let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
    let count = listing.entries.len();
    let leaf = ed.buf(buffer)?;
    let line = leaf.line_of(leaf.point()) as i64;
    let last = count as i64;
    let line = (line + by).clamp(1.min(last), last.max(0)) as usize;
    let column = listing.name_column(line);
    let target = (leaf.line_start(line) + column).min(leaf.line_end(line));
    ed.set_point(buffer, target)
}

/// Put point on the name of entry `name`.
pub(crate) fn dired_goto(ed: &mut Ed, buffer: BufferId, name: &str) -> Result<(), WireError> {
    let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
    let Some(index) = listing.index_of(name) else {
        return Ok(());
    };
    let column = listing.name_column(index + 1);
    let leaf = ed.buf(buffer)?;
    let target = (leaf.line_start(index + 1) + column).min(leaf.line_end(index + 1));
    ed.set_point(buffer, target)
}

pub(crate) fn dired_index_at_point(ed: &Ed, buffer: BufferId) -> Result<Option<usize>, WireError> {
    let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
    let leaf = ed.buf(buffer)?;
    Ok(listing.entry_at_line(leaf.line_of(leaf.point())))
}

/// Set the mark of `count` entries from point (backwards for a negative count) and move
/// past them. `.` and `..` are not marked.
pub(crate) fn dired_set_mark(
    ed: &mut Ed,
    buffer: BufferId,
    mark: char,
    count: i64,
) -> Result<(), WireError> {
    for _ in 0..count.unsigned_abs() {
        if count < 0 {
            dired_move(ed, buffer, -1)?;
        }
        if let Some(index) = dired_index_at_point(ed, buffer)? {
            let listing = dired_mut(ed).buffers.get_mut(&buffer).expect("checked");
            let entry = &mut listing.entries[index];
            if !entry.is_dot() && entry.mark != mark {
                entry.mark = mark;
                dired_redraw_mark(ed, buffer, index);
            }
        }
        if count > 0 {
            dired_move(ed, buffer, 1)?;
        }
    }
    Ok(())
}

pub(crate) fn dired_change_all(
    ed: &mut Ed,
    buffer: BufferId,
    change: impl Fn(char) -> char,
) -> Result<usize, WireError> {
    let listing = dired_mut(ed)
        .buffers
        .get_mut(&buffer)
        .ok_or_else(not_dired)?;
    let mut changed = Vec::new();
    for (index, entry) in listing.entries.iter_mut().enumerate() {
        if entry.is_dot() {
            continue;
        }
        let new = change(entry.mark);
        if new != entry.mark {
            entry.mark = new;
            changed.push(index);
        }
    }
    for index in &changed {
        dired_redraw_mark(ed, buffer, *index);
    }
    Ok(changed.len())
}

/// The entries a command acts on: the marked ones, or else the one at point (not `.` or
/// `..`).
pub(crate) fn dired_targets(ed: &Ed, buffer: BufferId) -> Result<Vec<String>, WireError> {
    let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
    let marked: Vec<String> = listing
        .entries
        .iter()
        .filter(|e| e.mark == MARK)
        .map(|e| e.name.clone())
        .collect();
    if !marked.is_empty() {
        return Ok(marked);
    }
    match dired_index_at_point(ed, buffer)? {
        Some(index) if !listing.entries[index].is_dot() => {
            Ok(vec![listing.entries[index].name.clone()])
        }
        _ => Err(WireError::new(BAD_INPUT, "No file on this line")),
    }
}

/// Open the entry at point: a directory in dired, a file in a buffer visiting it.
pub(crate) fn dired_find_file(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let index = dired_index_at_point(ed, buffer)?
        .ok_or_else(|| WireError::new(BAD_INPUT, "No file on this line"))?;
    let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
    let entry = &listing.entries[index];
    let path = edom_api::fs::normalize(&listing.dir.join(&entry.name));
    // A link is followed now that the owner opens it (R42).
    let is_dir = entry.is_dir()
        || (entry.link
            && ed
                .files()
                .metadata(&path)
                .is_ok_and(|m| m.kind == FileKind::Dir));
    if is_dir {
        let came_from = match entry.name.as_str() {
            ".." => listing
                .dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned()),
            _ => None,
        };
        let id = ed.dired(&path)?;
        if let Some(name) = came_from {
            dired_goto(ed, id, &name)?;
        }
        return Ok(());
    }
    let id = ed.visit_file(&path)?;
    ed.switch_to_buffer(id)?;
    ed.note_file_opened(id);
    Ok(())
}

/// Show the parent directory with point on the directory this one is.
pub(crate) fn dired_up(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let dir = ed.dired_directory(buffer).ok_or_else(not_dired)?.to_owned();
    let Some(parent) = dir.parent() else {
        return Ok(());
    };
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
    let id = ed.dired(parent)?;
    if let Some(name) = name {
        dired_goto(ed, id, &name)?;
    }
    Ok(())
}

/// `dired-jump`: the directory of the buffer's file with point on the file; from a dired
/// buffer, its parent.
pub(crate) fn dired_jump(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    if ed.is_dired(buffer) {
        return dired_up(ed, buffer);
    }
    let file = ed.buffer_file(buffer).map(Path::to_owned);
    let dir = match ed.default_directory(buffer) {
        edom_api::FileName::Local(dir) => dir,
        remote @ edom_api::FileName::Remote(_) => {
            return ed
                .open_directory(Path::new(&remote.to_string()))
                .map(|_| ());
        }
    };
    let id = ed.dired(&dir)?;
    if let Some(name) = file.as_deref().and_then(Path::file_name) {
        dired_goto(ed, id, &name.to_string_lossy())?;
    }
    Ok(())
}

pub(crate) fn dired_paths(
    ed: &Ed,
    buffer: BufferId,
    names: &[String],
) -> Result<Vec<PathBuf>, WireError> {
    let dir = ed.dired_directory(buffer).ok_or_else(not_dired)?;
    Ok(names.iter().map(|n| dir.join(n)).collect())
}

/// Delete `names` of a dired buffer after a yes.
pub(crate) fn dired_delete_asking(
    ed: &mut Ed,
    buffer: BufferId,
    names: Vec<String>,
) -> Result<(), WireError> {
    let paths = dired_paths(ed, buffer, &names)?;
    let recursive = paths.iter().any(|path| {
        !ed.files().is_symlink(path)
            && ed
                .files()
                .list(path, 1)
                .is_ok_and(|entries| !entries.is_empty())
    });
    let question = match (recursive, names.len()) {
        (true, 1) => format!("Recursively delete {}?", names[0]),
        (true, _) => format!("Delete {}, recursively?", describe(&names)),
        (false, _) => format!("Delete {}?", describe(&names)),
    };
    ed.confirm(&question, move |ed| {
        // A save in flight would bring a deleted file back (spec/core/files.md#R73).
        ed.saves_wait()?;
        let mut done = 0;
        // As Emacs's dired: a failure does not stop the others, and is counted.
        let mut failed = Vec::new();
        for path in &paths {
            match ed.files().remove_tree(path) {
                Ok(()) => done += 1,
                Err(error) => failed.push(error),
            }
        }
        ed.dired_refresh_all();
        match failed.first() {
            Some(error) => Err(WireError::new(
                FILE_ERROR,
                format!(
                    "{} of {} deletion{} failed: {}",
                    failed.len(),
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" },
                    error.message
                ),
            )),
            None => {
                ed.set_message(match done {
                    1 => "1 deletion done".to_owned(),
                    n => format!("{n} deletions done"),
                });
                Ok(AfterPrompt::Done)
            }
        }
    })
}

/// Ask where `names` of a dired buffer go, and rename (`copy` false) or copy them there.
pub(crate) fn dired_transfer(ed: &mut Ed, buffer: BufferId, copy: bool) -> Result<(), WireError> {
    let names = dired_targets(ed, buffer)?;
    let sources = dired_paths(ed, buffer, &names)?;
    let dir = ed.dired_directory(buffer).ok_or_else(not_dired)?.to_owned();
    let verb = if copy { "Copy" } else { "Rename" };
    let question = match names.as_slice() {
        [one] => format!("{verb} {one} to: "),
        many => format!(
            "{} {} files to: ",
            if copy { "Copy" } else { "Move" },
            many.len()
        ),
    };
    let mut initial = ed.abbreviate_path(&dir);
    if !initial.ends_with('/') {
        initial.push('/');
    }
    let prompt = Prompt::call(question, move |ed, answer| {
        if answer.is_empty() {
            return Err(WireError::new(BAD_INPUT, "Empty file name"));
        }
        let target = ed.expand_path(answer, &dir);
        // `Foo` for the directory `foo` is the directory itself on APFS: a rename of
        // its spelling, not a move into it (R45).
        let target_is_dir = ed
            .files()
            .metadata(&target)
            .is_ok_and(|m| m.kind == FileKind::Dir)
            && !(sources.len() == 1 && sources[0] != target && same_file(ed, &sources[0], &target));
        let pairs: Vec<(PathBuf, PathBuf)> = if sources.len() == 1 && !target_is_dir {
            vec![(sources[0].clone(), target)]
        } else if target_is_dir {
            sources
                .iter()
                .map(|s| (s.clone(), target.join(s.file_name().unwrap_or_default())))
                .collect()
        } else {
            return Err(WireError::new(
                FILE_ERROR,
                format!("{} is not a directory", ed.abbreviate_path(&target)),
            ));
        };
        // Refused before anything is asked or created (R31).
        if let Some(error) = into_itself(ed, &pairs, copy) {
            ed.dired_refresh_all();
            return Err(error);
        }
        let existing: Vec<String> = pairs
            .iter()
            .filter(|(from, to)| !same_file(ed, from, to) && ed.files().metadata(to).is_ok())
            .map(|(_, to)| ed.abbreviate_path(to))
            .collect();
        if existing.is_empty() {
            dired_do_transfer(ed, &pairs, copy, false)?;
            return Ok(AfterPrompt::Done);
        }
        let question = match existing.as_slice() {
            [one] => format!("File {one} exists; overwrite?"),
            many => format!("{} files exist; overwrite them?", many.len()),
        };
        ed.confirm(&question, move |ed| {
            dired_do_transfer(ed, &pairs, copy, true)?;
            Ok(AfterPrompt::Done)
        })?;
        Ok(AfterPrompt::Done)
    })
    .keep_order()
    .completion(PathCompletion {
        dir: ed
            .dired_directory(buffer)
            .unwrap_or(Path::new("/"))
            .to_owned(),
    })
    .initial_input(initial);
    ed.prompt(prompt)
}

/// Rename or copy each `(from, to)`. With `replace`, a file in the way is removed first.
pub(crate) fn dired_do_transfer(
    ed: &mut Ed,
    pairs: &[(PathBuf, PathBuf)],
    copy: bool,
    replace: bool,
) -> Result<(), WireError> {
    // A save in flight lands before its file moves (spec/core/files.md#R73).
    ed.saves_wait()?;
    // Checked again after the question: the tree may have changed meanwhile (R31).
    if let Some(error) = into_itself(ed, pairs, copy) {
        ed.dired_refresh_all();
        return Err(error);
    }
    let mut done = 0;
    let mut failed = None;
    for (from, to) in pairs {
        if from == to {
            continue;
        }
        // The file itself under another spelling: renamed to it, never removed (R45;
        // a copy was refused above).
        let in_the_way = match same_file(ed, from, to) {
            true => None,
            false => ed.files().metadata(to).ok(),
        };
        if let Some(metadata) = in_the_way {
            if !replace || metadata.kind == FileKind::Dir {
                failed = Some(WireError::new(
                    FILE_ERROR,
                    format!("{} exists", ed.abbreviate_path(to)),
                ));
                break;
            }
            if copy {
                if let Err(error) = ed.files().remove_file(to) {
                    failed = Some(file_error(&error));
                    break;
                }
            }
        }
        let result = if copy {
            ed.files().copy_tree(from, to)
        } else {
            ed.files().rename(from, to)
        };
        match result {
            Ok(()) => {
                done += 1;
                if !copy {
                    ed.files_moved(from, to);
                }
            }
            Err(error) => {
                failed = Some(file_error(&error));
                break;
            }
        }
    }
    ed.dired_refresh_all();
    // Point goes to a file that was given a new name here.
    if let [(_, to)] = pairs {
        let current = ed.current_buffer();
        if ed.dired_directory(current) == to.parent() {
            if let Some(name) = to.file_name() {
                dired_goto(ed, current, &name.to_string_lossy())?;
            }
        }
    }
    if let Some(error) = failed {
        return Err(error);
    }
    let what = if copy { "Copied" } else { "Moved" };
    ed.set_message(match done {
        1 => format!("{what} 1 file"),
        n => format!("{what} {n} files"),
    });
    Ok(())
}

/// Ask for a directory to create, with its missing parents.
pub(crate) fn dired_create_directory(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let dir = ed.dired_directory(buffer).ok_or_else(not_dired)?.to_owned();
    let mut initial = ed.abbreviate_path(&dir);
    if !initial.ends_with('/') {
        initial.push('/');
    }
    let completion = PathCompletion { dir: dir.clone() };
    let prompt = Prompt::call("Create directory: ", move |ed, answer| {
        if answer.is_empty() {
            return Err(WireError::new(BAD_INPUT, "Empty directory name"));
        }
        let path = ed.expand_path(answer, &dir);
        if ed.files().metadata(&path).is_ok() {
            return Err(WireError::new(
                FILE_ERROR,
                format!("{} exists", ed.abbreviate_path(&path)),
            ));
        }
        ed.files()
            .create_dir_all(&path)
            .map_err(|e| file_error(&e))?;
        ed.dired_refresh_all();
        if path.parent() == Some(dir.as_path()) {
            if let Some(name) = path.file_name() {
                dired_goto(ed, buffer, &name.to_string_lossy())?;
            }
        }
        Ok(AfterPrompt::Done)
    })
    .keep_order()
    .completion(completion)
    .initial_input(initial);
    ed.prompt(prompt)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: packages/dired#R5
    #[test]
    fn the_locale_chooses_iso_style_and_none_set_is_traditional() {
        assert!(!iso_style(None));
        assert!(!iso_style(Some("C")));
        assert!(!iso_style(Some("POSIX")));
        assert!(iso_style(Some("en_GB.UTF-8")));
        assert!(iso_style(Some("")));
    }
}
