# The dired package

The package `dired` (`packages/dired`) shows directories in read-only buffers and acts on
their files: open, mark, delete, rename, copy and create directories, as Emacs's dired with
evil-collection's keys (`docs/design/decisions/dired.md`, DIRED-0001 to DIRED-0005).

## 1. Scope

In scope: the dired buffer and its listing format; moving, marking and opening; the file
operations and their questions; refresh; the services through which the core opens,
reverts and names the directory of a dired buffer.

Not in scope: the file system itself (the broker's file access); saving and restoring a
session (the core saves a buffer whose `Directory` service answers as
`(directory "PATH")` and restores it through `OpenDirectory`); `SPC d`, which the example
configuration binds in `evil-leader` to `dired-jump`.

## 2. Terms

- **Dired buffer**: a buffer this package made and lists (`is_dired`).
- **Listing**: the directory (an absolute, canonical path) and its entries, each with a
  name, kind, link flag, size (bytes), mode bits, link count, owner, group, modification
  time (seconds since 1970) and a mark.
- **Mark**: one of ` ` (none), `*` (marked), `D` (flagged for deletion).
- **Entry line**: buffer line `i + 1` (0-based buffer lines) shows entry `i`; line 0 is the
  header.
- **Name column**: the column, in characters, where an entry's name starts on its line.
- **Targets**: the marked (`*`) entries in listing order or, if none, the entry at point if
  it is not `.` or `..`.
- **Count**: the command's prefix argument, 1 if none.

## 3. Interface

Manifest: `dired`, on by default; paths: "directories it is asked to list, and the files
acted on there"; no programs, settings or dependencies.

Major mode `dired-mode`, parent `special-mode`, mode name `Dired`.

Layers `dired` (every state), `dired/normal` (evil's normal state, evil-collection's keys),
`dired/emacs` (evil off, dired mode's keys), all at `NODE_PRECEDENCE`, applying in dired
buffers (`FocusLayer`); `dired-mode-map` is an alias of `dired`.

| Command | Effect | `dired/normal` | `dired/emacs` | `global` |
|---|---|---|---|---|
| `dired` | `external` | | | `C-x d` |
| `dired-jump` | `external` | | | `C-x C-j` |
| `dired-next-line` | `local` | `j` | `n`, `SPC`, `C-n` | |
| `dired-previous-line` | `local` | `k` | `p`, `DEL`, `C-p` | |
| `dired-find-file` | `external` | `RET`, `g f` | `RET`, `f`, `e` | |
| `dired-up-directory` | `external` | `-`, `^` | `^` | |
| `dired-mark` | `local` | `m` | `m` | |
| `dired-unmark` | `local` | `u` | `u` | |
| `dired-flag-file-deletion` | `local` | `d` | `d` | |
| `dired-unmark-all-marks` | `local` | `U` | `U` | |
| `dired-toggle-marks` | `local` | `t` | `t` | |
| `dired-do-flagged-delete` | `external` | `x` | `x` | |
| `dired-do-delete` | `external` | `D` | `D` | |
| `dired-do-rename` | `external` | `R` | `R` | |
| `dired-do-copy` | `external` | `C` | `C` | |
| `dired-create-directory` | `external` | `+` | `+` | |
| `dired-copy-filename-as-kill` | `local` | `Y` | `w` | |
| `quit-window` (core) | | `q` | `q` | |
| `revert-buffer` (core) | | `g r` | `g` | |

Services provided: `ModeLineClick` (part `dir` runs `dired-jump`), `FocusLayer`,
`Directory`, `OpenDirectory`, `Revert`. Events used: `KillBuffer`, `FilesChanged`.

Rust trait `Dired` on `Ed`: `is_dired`, `set_dired_time_format(local, iso)`,
`dired_directory`, `dired_entries`, `dired_entry_at_point`, `dired_refresh`,
`dired_refresh_all`, `dired(dir)`. Constants `DIRED_LAYER`, `DIRED_NORMAL_LAYER`,
`DIRED_EMACS_LAYER`, `DIRED_MODE`, `NOT_DIRED = "not-dired"`,
`DIRED_MAX_ENTRIES = 100_000`.

No settings or faces of its own. Functions of the registry (edom decision 0184), by dired's
names, which any language calls: `dired-get-marked-files`, `dired-get-filename`,
`dired-current-directory` (R46 to R48).

### Dired's options and hooks

The audit of step 11 of edom's package model (2026-11-30): each user option and hook of
Emacs's dired (`dired.el` and `dired-aux.el`, as its manual and docstrings describe them),
and what this package does about it. **Provided** names edom's equivalent; **hard-coded**
says what the package does instead, on purpose; **out** says why there is nothing. The
package has no settings, so no upstream option is an alias (edom design §8.7).

| Option or hook | Status | What edom does, or why not |
|---|---|---|
| `dired-mode-hook` | provided | the core runs a major mode's `MODE-hook` (`run-mode-hooks`) for `dired-mode` as for any mode |
| `dired-before-readin-hook`, `dired-after-readin-hook` | out | the listing is written by the package from the broker's file access, not read from `ls` into the buffer; there is no point between reading and writing for a hook to change |
| `dired-initial-position-hook` | out | point's first place is fixed by R3 and R10; a hook to move it is a feature not built |
| `dired-load-hook` | out | obsolete in Emacs; the package is enabled when the session starts |
| `dired-listing-switches` | hard-coded | one format, `ls -al`'s as ls-lisp writes it (R4 to R6); no `ls` is run, so there are no switches to pass |
| `dired-use-ls-dired`, `dired-ls-F-marks-symlinks` | hard-coded | no `ls` is run (R42); links are marked by the `l` of the mode string only |
| `dired-subdir-switches` | out | no subdirectories are inserted into a listing |
| `dired-chown-program`, `dired-chmod-program`, `dired-touch-program` | out | no chown, chmod or touch commands; the package runs no programs (section 7) |
| `dired-trivial-filenames` | out | no command skips trivial names |
| `dired-keep-marker-rename`, `dired-keep-marker-copy` | hard-coded | marks are kept by name across a refresh (R11); a renamed or copied file's new name is unmarked, as with these set to nil |
| `dired-keep-marker-hardlink`, `dired-keep-marker-symlink` | out | no commands make links |
| `dired-dwim-target` | hard-coded | nil: the target is read starting at this buffer's directory (R17), never another window's |
| `dired-copy-preserve-time` | hard-coded | nil: a copy keeps the permission bits, not the modification time |
| `dired-copy-dereference` | hard-coded | a target is copied as what it points to, a link below it as a link (R19, R35, R43) |
| `dired-recursive-deletes` | hard-coded | `top`: one question per deletion that names the recursion (R16) |
| `dired-recursive-copies` | hard-coded | `always`: directories are copied with everything in them without a question of their own (R19); overwriting still asks (R18) |
| `dired-create-destination-dirs`, `dired-create-destination-dirs-on-trailing-dirsep` | hard-coded | nil: a missing directory of the target is the file system's error |
| `dired-vc-rename-file` | out | a rename is the file system's; version control is the porcelains' |
| `dired-auto-revert-buffer` | hard-coded | every dired buffer is listed again after each file operation and `FilesChanged` (R12) |
| `dired-no-confirm`, `dired-deletion-confirmer` | hard-coded | deleting and overwriting always ask, yes or no (R16, R18): a destructive command never runs unasked (section 7) |
| `dired-always-read-filesystem` | hard-coded | a refresh always reads the directory again (R11) |
| `dired-kill-when-opening-new-dired-buffer` | hard-coded | nil: a directory's buffer stays when another is opened (R2) |
| `dired-clean-up-buffers-too`, `dired-clean-confirm-killing-deleted-buffers` | out | buffers visiting a deleted file are kept; nothing offers to kill them |
| `dired-hide-details-hide-symlink-targets`, `dired-hide-details-hide-information-lines`, `dired-hide-details-preserved-columns` | out | no `dired-hide-details-mode` |
| `dired-switches-in-mode-line` | out | there are no switches (above) |
| `dired-mark-region` | out | marks act on a count of lines from point (R13), not on the region |
| `dired-free-space` | out | the header line names only the directory (R4) |
| `dired-movement-style` | hard-coded | nil: moving stops at the first and last entries (R8) |
| `dired-filename-display-length` | hard-coded | nil: names are shown whole, escaped (R32) |
| `dired-isearch-filenames` | out | no dired search of its own |
| `dired-do-revert-buffer` | hard-coded | buffers visiting a renamed file follow it (R19's `files_moved`) |
| `dired-compress-file-suffixes`, `dired-compress-files-alist`, `dired-compress-directory-default-suffix`, `dired-compress-file-default-suffix` | out | no compression commands |
| `dired-confirm-shell-command`, `dired-maybe-use-globstar` | out | no shell commands on files |
| `dired-mouse-drag-files`, `dired-make-directory-clickable` | out | no mouse actions in a listing |

Totals: 1 provided, 16 hard-coded, 17 out (rows; the functions of R46 to R48 besides).

## 4. Behaviour

### The buffer

- **R1.** A dired buffer MUST be read-only, in `dired-mode`, and its text MUST be written
  outside the transaction log (no transaction names it).
- **R2.** There MUST be at most one dired buffer per directory per workspace; showing a
  directory that has one refreshes it (R11) instead. A new buffer is named after the
  directory's last component (`/` for the root); if taken, `NAME<PARENT>`; if that is taken,
  `NAME<2>`, `NAME<3>`, ...
- **R3.** `dired DIR` (or the directory read with completion, prompt
  `Dired (directory): `) MUST expand DIR against the current buffer's default directory,
  canonicalise it, refuse a non-directory with `file-error` `PATH is not a directory`, and
  make the dired buffer current. A new buffer's point is on the first entry that is not `.`
  or `..`.

### The listing format

- **R4.** The text MUST be `  DIR:\n` (DIR abbreviated, `~/proj`), then one line per entry
  and a newline after each:
  `M PERMS LINKS USER GROUP SIZE TIME NAME`, where M is the mark; PERMS is `l`, `d`, `-` or
  `?` (link, directory, file, other) and three `rwx` triples, or `?????????` with no mode;
  LINKS is right-aligned in 3 (`?` if unknown); USER and GROUP are names (the id if the name
  is unknown, `?` with no id) left-aligned to the widest; SIZE in bytes right-aligned to the
  widest. A truncated listing (R7) ends with `  (only the first 100000 entries are listed)\n`.
- **R5.** TIME is written as ls-lisp's `ls-lisp-format-time`. Recent means
  `0 ≤ now − modified ≤ 15 778 476` seconds. ISO style: recent `MM-DD HH:MM`, else
  `YYYY-MM-DD ` (one trailing space). Traditional: recent `Mon DD HH:MM`, else
  `Mon DD  YYYY` (DD right-aligned in 2). With no time or one that cannot be converted:
  `Unk  0  0000`. ISO style is used iff one of `LC_ALL`, `LC_TIME`, `LANG` is set and the
  first set is neither `C` nor `POSIX`; with none set, traditional style. Local time is the
  C library's zone.
- **R6.** Entries MUST be `.`, `..`, then the directory's names sorted by byte order.
- **R7.** At most `DIRED_MAX_ENTRIES` (100 000) names MUST be listed; more found sets the
  truncated note.

### Moving and opening

- **R8.** Moving (`dired-next-line`, `dired-previous-line`, by count) MUST clamp to the
  entry lines and put point on the name column. Every redraw keeps point on the name of the
  same entry, or on the same line.
- **R9.** `dired-find-file` on a directory MUST show it in dired (on `..`, with point on the
  directory it came from); on a file, visit it, make it current and note it as opened. On
  the header: `bad-input` `No file on this line`.
- **R10.** `dired-up-directory` MUST show the parent with point on this directory (nothing
  at the root). `dired-jump` in a dired buffer does the same; elsewhere it shows the buffer's
  default directory with point on the buffer's file.

### Refresh

- **R11.** Refreshing (`revert-buffer`, `g r`/`g`) MUST read the directory again, keep the
  marks of entries still there, and keep point on the same name.
- **R12.** After any file operation of the package, and on `FilesChanged`, every dired
  buffer MUST be refreshed; one whose directory can no longer be read is left as it was.

### Marks

- **R13.** `dired-mark`, `dired-unmark`, `dired-flag-file-deletion` MUST set the mark of
  count entries from point and move past them (a negative count goes back first). `.` and
  `..` MUST never be marked. Only the mark column of the changed line is redrawn; marks are
  not edits (the buffer stays unmodified).
- **R14.** `dired-unmark-all-marks` MUST clear every mark and flag and say
  `N marks removed`. `dired-toggle-marks` MUST swap ` ` and `*` and leave `D`.

### Operations

- **R15.** `dired-do-flagged-delete` with nothing flagged MUST say
  `(No deletions requested)` and ask nothing. `dired-do-delete` deletes the targets.
- **R16.** Deleting MUST first ask, yes or no: `Recursively delete NAME?` (one target that is
  a non-empty directory, not a link), `Delete N files, recursively?` (several, any such),
  else `Delete NAME?` or `Delete N files?`. On yes it removes each in order (a directory
  with everything in it; a link itself, never what it points to), goes on past a failure
  (R28), refreshes (R12), and says `1 deletion done` or
  `N deletions done`. On no: `Cancelled` (the core's) and nothing removed.
- **R17.** `dired-do-rename` / `dired-do-copy` MUST read a target with path completion,
  initial input the directory with a trailing `/`, prompt `Rename NAME to: ` / `Copy NAME to: `
  for one target, `Move N files to: ` / `Copy N files to: ` for several. An empty answer:
  `bad-input` `Empty file name`. One source and a target that is not a directory: that
  path; a directory target: each source into it under its name; several sources and a
  non-directory target: `file-error` `PATH is not a directory`.
- **R18.** If any destination exists (other than its own source), it MUST ask
  `File PATH exists; overwrite?` or `N files exist; overwrite them?`; only on yes is it
  replaced. A directory in the way is never replaced (`file-error` `PATH exists`). A copy
  removes the file in the way first; a rename renames over it.
- **R19.** Copying MUST copy directories with everything in them; a link to a directory
  inside a copied tree MUST be refused at the link with a `file-error` (what was copied
  before it stays). Renaming MUST tell the editor (`files_moved`) so buffers visiting a
  moved file follow it.
- **R20.** After a transfer: R12; with one pair whose destination is in the current dired
  buffer's directory, point goes to it; then `Moved|Copied 1 file` / `... N files`, or the
  first failure.
- **R21.** `dired-create-directory` MUST read a name (prompt `Create directory: `,
  completion and initial input as R17), refuse an empty name (`bad-input`
  `Empty directory name`) and an existing path (`file-error` `PATH exists`), create it with
  its missing parents, refresh, and put point on it if it is in this directory.
- **R22.** `dired-copy-filename-as-kill` MUST put the targets' names joined by single
  spaces on the kill ring and in the echo area.
- **R23.** A command that needs a dired buffer, run elsewhere, MUST fail with kind
  `not-dired` `Not a dired buffer`. A command that needs targets with none: `bad-input`
  `No file on this line`.

### Lifecycle

- **R24.** Killing a dired buffer MUST forget its listing.
- **R25.** A session MUST bring a dired buffer back by listing its directory again (marks
  are not kept).
- **R26.** With evil off the `dired/emacs` keys MUST apply; with evil on, `dired/normal`'s.

### Settled cases

- **R27.** When a directory has more than `DIRED_MAX_ENTRIES` names, the names listed MUST
  be its first `DIRED_MAX_ENTRIES` by byte order (R6), whatever order the file system lists
  them in, and no more than that many plus one MUST be kept in memory while reading
  (DIRED-0006).
- **R28.** Deleting (R16) MUST try every target, a failure not stopping the others; if any
  failed it MUST fail, after the refresh, with `file-error`
  `N of M deletions failed: FIRST-ERROR` (`deletion` when M is 1), as Emacs's dired; else
  R16's message.
- **R29.** `docs/reference/keys.md` MUST list the keys of both layers: the place `dired` is
  normal state (`dired`, `dired/normal`), `dired-emacs` is evil off (`dired`,
  `dired/emacs`).

### Hardening (bounds, errors, ordering)

- **R30.** A transfer (R17 to R20) MUST act on its pairs in order and stop at the first
  failure: pairs before it stay done, none after it is tried, R12 still runs, and the
  command fails with that failure's error (R20's message is not said). This differs from
  deletion on purpose (R28), as Emacs's `dired-do-rename` and `dired-do-copy` do.
- **R31.** Copying or renaming a directory to itself or to a path below it MUST be refused
  before anything is created, with `file-error`
  `Cannot copy|move DIR into its own subdirectory`; nothing is created or moved, R12 runs.
- **R32.** Each entry MUST occupy exactly one buffer line. In NAME, a control character
  (U+0000 to U+001F, U+007F, and the C1 controls U+0080 to U+009F) and a format character of SEC-0087 (bidirectional embeddings,
  overrides and isolates, zero-width characters) MUST be written escaped, each UTF-8 byte
  as `\NNN` (three octal digits, as `ls -b`), and a `\` in a name as `\\`; name columns,
  marks and targets are those of the listed entry, never found by reading the text back.
  So a name with a newline cannot shift later entries onto other lines (where `m`, `D` or
  `RET` would act on an entry other than the one shown), and no name can look like
  another.
- **R33.** Entries whose names are not valid UTF-8 MUST NOT be listed (the file access
  leaves them out, `core/src/fs.rs` `read_dir`). Deleting a directory that holds one fails
  at that directory (it is not empty) and counts as a failure under R28.
- **R34.** Which path is a link MUST be decided for each path when it is removed, not when
  the question was asked: a target that became a link after `Delete NAME?` is removed as a
  link (R16). A target that is gone by then is a failure under R28.
- **R35.** A target that is itself a link MUST be copied as what it points to (a link to a
  directory copies that directory, R19 applying inside it) and renamed as the link.
- **R36.** Every command that changes the file system (R15 to R21) MUST name its
  targets by the listing as it was when the command ran: a refresh between the command and
  its answer (`FilesChanged`, auto-revert) does not change which paths are acted on, and
  the question names exactly those paths.
- **R37.** `OpenDirectory` (find-file on a directory, a session's directory buffer) of a
  path that cannot be listed MUST fail with `file-error` and the file system's message, and
  MUST make no buffer.
- **R38.** Disabling the package MUST forget every listing: the dired buffers stay with
  their last text, read-only, and are no longer dired buffers (`is_dired` false, no
  `dired` layers apply); `find-file` of a directory then fails with `file-error`
  `PATH is a directory, and no package shows directories` (the core's).
- **R39.** The commands that read or change the file system (`dired`, `dired-jump`,
  `dired-find-file`, `dired-up-directory`, R15 to R21) MUST be `external`, so a guarded
  package, its hooks and timers, and the remote-control client without `external` cannot
  run them (spec/security/principals.md); the marking and moving commands are `local` and
  touch no file.

### Third pass (2026-11-21)

- **R40.** The header line's directory MUST be written as R32 writes a name (its
  abbreviated path, each character R32 escapes escaped), so that a directory whose path
  holds a line break still has entry `i` on buffer line `i + 1` (R4) and no key acts on an
  entry other than the one its line shows.
- **R41.** Every question, message and buffer name that names an entry or a path (R2's
  buffer name, R16's and R18's questions, R17's and R21's prompts, R20's and R28's
  messages, R31's refusal) MUST write each name as R32 does. A name holding a
  bidirectional override cannot then make `Delete NAME?` read as another file's name, nor a
  line break split the question over lines.
- **R42.** An entry that is a link MUST be listed from the link's own metadata (as `ls -l`
  and ls-lisp do: kind `l`, the link's size, owner and times); what it points to MUST NOT
  be looked up while listing, only when the owner opens (R9) or acts on (R16 to R19) that
  entry. A repository's link into an automounted path (`/net/HOST/...`, which macOS mounts
  on the first look) then neither blocks the editor's thread while the directory is listed
  nor tells HOST that the owner listed it.
- **R43.** Inside a copied directory (R19), a link to anything other than a directory MUST
  be made again as a link with the same target text, never copied as what it points to, as
  Emacs's `copy-directory` does. Copying a repository's tree then cannot turn its link to
  `~/.ssh/id_ed25519` into a copy of the key at the destination. (R35 still copies a
  target that is itself a link as what it points to: the owner named that one.)
- **R44.** Removing a directory with everything in it (R16) MUST NOT follow a link that
  replaced a directory during the walk: each directory is opened without following links
  and its entries removed relative to it (as `std::fs::remove_dir_all` does since
  CVE-2022-21658), and a directory that became a link after it was looked at is removed as
  a link. Otherwise another user who can write in a shared directory (`/tmp`), or a program
  of the repository running meanwhile, swaps a subdirectory for a link to `~` and the
  deletion empties the home directory.

### Hardening, third pass (2026-11-22)

- **R45.** Whether a destination "exists" (R18) and whether a pair is a file onto itself
  MUST be decided by the file, not by the path's spelling: a destination that is the same
  file as its source (same device and inode once links are followed) MUST be taken as the
  source itself. APFS is case-insensitive and normalization-insensitive by default, so
  `Foo` and `foo`, or `café` typed NFC and the NFD name on disk, name one file; so does a
  path through a link to the source's directory. For such a pair a rename MUST rename
  (changing only how the name is written, a directory included: neither R31's
  `into its own subdirectory` nor `PATH exists`) without the overwrite question, and a copy
  MUST be refused before anything is removed, with `file-error`
  `Cannot copy NAME onto itself`. Above all, R18's "a copy removes the file in the way
  first" MUST NOT remove a file that is the source.

### Functions (audit, 2026-11-30)

These are what dired's users' code most often asks of a dired buffer. They act on the
current buffer and keep dired's argument and value shapes (edom decision 0184; design
§8.7).

- **R46.** `dired-get-marked-files` MUST give the names of the entries marked `*` in listing
  order or, if none is, the entry on point's line if it is not `.` or `..`; as absolute
  names, or as names in the directory when its first argument (LOCALP) is non-nil; nil when
  there is no such entry. Flagged (`D`) entries are not marked.
- **R47.** `dired-get-filename` MUST give the entry on point's line as R46 names it (LOCALP
  its first argument), nil on a line that shows no entry, and fail with `bad-input`
  ``Cannot operate on `.' or `..'`` on `.` or `..` unless its second argument is non-nil.
  `dired-current-directory` MUST give the listed directory with a trailing `/`.
- **R48.** In a buffer that is not a dired buffer they MUST fail with `not-dired`, and an
  argument of dired's that is not taken (R46's ARG, FILTER, DISTINGUISH-ONE-MARKED,
  ERROR-IF-NONE-P; `dired-current-directory`'s LOCALP), given non-nil, MUST be refused with
  `bad-input` rather than ignored. They change nothing (`pure`).

## 5. State and persistence

In memory: per dired buffer its listing (entries, marks, name columns, truncation) and the
time format (from the environment on first use). On disk: nothing of its own; the session
file holds `(directory "PATH")` for each dired buffer (the core's format).

## 6. Errors

| Kind | Message | When |
|---|---|---|
| `not-dired` | `Not a dired buffer` | R23 |
| `bad-input` | `No file on this line` | R9, R23 |
| `bad-input` | `Empty file name`, `Empty directory name` | R17, R21 |
| `file-error` | `PATH is not a directory` | R3, R17 |
| `file-error` | `PATH exists` | R18, R21 |
| `file-error` | the file system's message | any read, remove, rename, copy or create |
| `file-error` | `N of M deletions failed: FIRST-ERROR` | R28 |
| `bad-input` | ``Cannot operate on `.' or `..'`` | R47 |
| `bad-input` | `FUNCTION: argument N is not supported here` | R48 |
| `file-error` | `Cannot copy DIR into its own subdirectory`, `Cannot move ...` | R31 |
| `file-error` | `PATH is a directory, and no package shows directories` (the core's) | R38 |

## 7. Security

Runs as `dired`. Every read and change goes through the broker's file access
(`ed.broker().files()`). Every command that changes or reads the file system is `external`;
deleting and overwriting ask first, a question answered in the minibuffer (R16, R18).
Deleting never follows links (R16); copying refuses links to directories inside a tree
(R19). It runs no programs.

Untrusted input is a directory's contents: a malicious repository chooses names, links,
sizes and depth. Names are shown escaped (R32), never followed when deleting (R16, R34),
capped in number (R7, R27); copying stops at links to directories (R19) and refuses a tree
into itself (R31). Every destructive command asks with the paths it will act on (R16, R18,
R36), and only the owner's commands run them (R39). Reads and changes check no grant of
their own: the broker's file access allows every path for the package (its `check` is a
stub, `core/src/fs.rs` `FileAccess::check`).

The directory's own path is escaped too (R40), and so is every name a question or message
shows (R41). Listing never looks through a link (R42), so a link into an automounted path
cannot stall the editor or reach a host; a copied tree keeps its links as links (R43), so a
link to a private file is not copied out as its contents; and a deletion cannot be steered
out of the tree by a directory swapped for a link while it runs (R44).

## 8. Performance

- **P1.** A listing MUST read at most `DIRED_MAX_ENTRIES + 1` names (R7) and look up each
  owner and group id once per listing. No bench measures listing time.
- **P2.** File operations (R16, R19, R21) and listings run on the editor's thread and are
  bounded only by the file system: deleting or copying a large tree blocks input for as
  long as it takes. They SHOULD run off the editor's thread with progress and `C-g`
  (invariant 5); see D1.

## 9. Conformance

| Rule | Test (in `tests/dired.rs`) |
|---|---|
| R1 | `spc_d_lists_the_directory_of_the_file_with_point_on_it` |
| R2 | `find_file_and_dired_open_directories`; the `<2>` names unchecked |
| R3 | `find_file_and_dired_open_directories`, `spc_d_lists_the_directory_of_the_file_with_point_on_it` |
| R4 | `spc_d_lists_the_directory_of_the_file_with_point_on_it`, `on_the_real_file_system_links_are_removed_not_followed` (`l`); truncation note unchecked |
| R5 | `times_are_written_as_ls_lisp_writes_them`; the environment's choice: `src/lib.rs::tests::the_locale_chooses_iso_style_and_none_set_is_traditional` (reading the variables unchecked) |
| R6 | `spc_d_lists_the_directory_of_the_file_with_point_on_it` |
| R7 | `core/src/fs.rs::tests::the_first_entries_by_name_are_kept_and_more_is_said` (the note unchecked) |
| R8 | `j_k_ret_and_minus_move_and_open`, `times_are_written_as_ls_lisp_writes_them` |
| R9 | `j_k_ret_and_minus_move_and_open` |
| R10 | `spc_d_lists_the_directory_of_the_file_with_point_on_it`, `j_k_ret_and_minus_move_and_open` |
| R11 | `plus_creates_directories_and_g_r_refreshes` |
| R12 | `marks_flags_and_deletion`, `plus_creates_directories_and_g_r_refreshes`; `FilesChanged` unchecked here |
| R13 | `marks_flags_and_deletion` |
| R14 | `marks_flags_and_deletion` |
| R15 | `marks_flags_and_deletion` |
| R16 | `marks_flags_and_deletion`, `on_the_real_file_system_links_are_removed_not_followed` |
| R17 | `rename_and_copy_ask_for_a_target_and_before_replacing` |
| R18 | `rename_and_copy_ask_for_a_target_and_before_replacing`, `on_the_real_file_system_links_are_removed_not_followed` |
| R19 | `on_the_real_file_system_links_are_removed_not_followed`; `files_moved` in `rename_and_copy_ask_for_a_target_and_before_replacing` |
| R20 | `rename_and_copy_ask_for_a_target_and_before_replacing` |
| R21 | `plus_creates_directories_and_g_r_refreshes` |
| R22 | unchecked |
| R23 | `marks_flags_and_deletion` (`D` on `.` fails); `not-dired` unchecked |
| R24 | unchecked |
| R25 | `a_dired_buffer_comes_back_with_the_session` |
| R26 | `emacs_keys_when_evil_is_off` |
| R27 | `core/src/fs.rs::tests::the_first_entries_by_name_are_kept_and_more_is_said` |
| R28 | `a_failed_deletion_does_not_stop_the_others` |
| R29 | the distribution's every_key_a_guide_names_runs_its_command_in_a_fresh_edom |
| P1 | unchecked |

| R30 | unchecked |
| R31 | `a_directory_is_not_copied_or_moved_into_itself` |
| R32 | `a_name_with_a_newline_or_a_format_character_takes_one_line_escaped` |
| R33 | unchecked |
| R34 | unchecked |
| R35 | unchecked |
| R36 | unchecked |
| R37 | unchecked |
| R38 | unchecked |
| R39 | unchecked |
| R40 | `a_directory_with_a_line_break_in_its_path_keeps_its_lines` |
| R41 | `a_directory_with_a_line_break_in_its_path_keeps_its_lines` (the deletion question; the rename, copy and create questions and the buffer name unchecked) |
| R42 | unchecked (`MemFs` has no links; the core's `link_metadata` is `core/src/fs.rs`'s) |
| R43 | `on_the_real_file_system_links_are_removed_not_followed`; `core/src/fs.rs::tests::links_in_a_tree_are_copied_and_removed_as_links` (the broker's copy) |
| R44 | `core/src/fs.rs::tests::links_in_a_tree_are_copied_and_removed_as_links` (links removed as links; a swap mid-delete is `std::fs::remove_dir_all`'s) |
| P2 | unchecked |
| R45 | `tests/dired.rs::a_file_under_another_spelling_is_the_file_itself` (on the real file system: through a link always, the case-only spellings where the volume ignores case; NFC against NFD untested) |
| R46 | `dired_get_marked_files_gives_the_marked_or_the_file_at_point` |
| R47 | `dired_get_filename_and_current_directory_read_the_line_and_listing` |
| R48 | `dired_get_marked_files_gives_the_marked_or_the_file_at_point`, `dired_get_filename_and_current_directory_read_the_line_and_listing` |

Unchecked: R2's numbered names, R4's truncation note, R5's reading of the variables, R12 on
`FilesChanged`, R22, R23's `not-dired`, R24, R30, R33 to R39, R42, P1, P2 (13 rules
wholly unchecked, 6 partly, R41's other questions among them).

### Tests to tag

None: every test cited above carries its `// spec:` comment.

## 10. Divergences

- **D1.** P2: deletion, copying and renaming run on the editor's thread
  (`dired_delete_asking`, `dired_do_transfer` in `src/lib.rs`), unbounded
  in time. Left on purpose for now: P2 is a SHOULD, and moving them off the thread needs a
  job with progress and `C-g` that R12, R20 and R28's messages then wait on, a design of
  its own (the vc package's job queue is the nearest model).
- **D2** (resolved). R31: nothing checked a destination inside its source, so copying `a`
  to `a/b` copied `a/b` into itself until a path was too long, and renaming failed with the
  system's `Invalid argument`. Both are now refused before anything is asked or created,
  and again after the overwrite question (`a_directory_is_not_copied_or_moved_into_itself`).
- **D3** (resolved). R32: names were written as they are, so a name with a newline took two
  lines and every later entry was acted on from the line below the one showing it. Names
  are now escaped as `ls -b` does
  (`a_name_with_a_newline_or_a_format_character_takes_one_line_escaped`).

Found in the third pass (2026-11-21); the rules stand, the code is to follow.

- **D4, D6, D7, D8: resolved on 2026-11-22 (branch `data-and-packages`); D5 in part.** D4
  (R40): the header's path is `escaped_name`d. D5 (R41): `describe` escapes a single name,
  so `Delete NAME?` is; the rename, overwrite and create questions and the buffer name are
  still raw. D6 (R42): entries are listed from `FileAccess::link_metadata` (`lstat`), and
  `RET` on a link looks up what it leads to then; the core's `RealFs::read_dir` no longer
  follows a link to tell a directory (spec/security/broker.md#R57). D7 (R43): the broker's
  `copy_tree` makes every link below the top again as a link (`FileSystem::copy_link`),
  links to directories included (they were refused). D8 (R44): `remove_tree` is
  `FileSystem::remove_tree`, which `RealFs` does with `std::fs::remove_dir_all` after an
  `lstat` of the top. The texts as found:
- **D4 (R40).** The header is `format!("  {shown_dir}:\n")` with `shown_dir` the raw
  abbreviated path (`src/lib.rs:208`, from `:584-589`): a directory named
  `a\nb` takes two header lines, so buffer line 2 shows entry 0 while
  `entry_at_line(2)` (`:245-248`) is entry 1; `m`, `D` and `RET` act on the entry below
  the one shown. R32's fix escaped entries only.
- **D5 (R41).** Questions and messages use the raw names: `describe` (`lib.rs:353-358`)
  in `Delete NAME?` (`:891-895`), `Rename NAME to: ` (`:945-952`), the overwrite question
  and `PATH exists` (`:988-991`, `:1031`), `Create directory`'s `PATH exists` (`:1103`),
  and the buffer name from the raw last component (`:655-668`). The core cleans only Lisp
  prompts' text (spec/input/minibuffer.md#R79), not a native package's question.
- **D6 (R42).** `read_listing` reads every entry's metadata with `metadata(&path)`
  (`lib.rs:532`), which follows links (`core/src/fs.rs:796`, `std::fs::metadata`); only
  the `l` flag comes from `is_symlink` (`:560`). The broker's `FileAccess` has no call for
  a link's own metadata, so the fix starts in the core.
- **D7 (R43).** `copy_below` takes each entry's kind from `metadata` (links followed) and
  copies a link to a file as its contents (`core/src/fs.rs:430-433`); only links to
  directories are refused (`:434-437`).
- **D8 (R44).** `remove_tree` checks `is_symlink(path)` and then lists and recurses by path
  (`core/src/fs.rs:404-418`): a directory swapped for a link between the check and
  `list` is walked through the link.
- **D9 (R38).** Disabling leaves `is_dired` true for a buffer made by `C-x d`, `dired-jump`
  or `RET`: the listing state is first set from a command (`dired_mut`, `lib.rs:132-135`),
  commands do not run as their package (spec/packages/api.md#R42, D3), so the state is
  recorded against no package and no disable drops it. A first listing made through
  `OpenDirectory` (find-file of a directory) runs as the package and is dropped.

Found in the third pass of 2026-11-22, by reading the code; the rule stands, the code is to
follow:

- **D10 (R45; serious: data loss).** Resolved (fourth round): `same_file` (`src/lib.rs`) takes a destination whose resolved path is the source's as the source: a copy onto it is refused first (`Cannot copy NAME onto itself`), it never counts as existing, a single source renamed to its own other spelling is not taken as a directory to move into, and the rename renames. As found: `dired_transfer` and `dired_do_transfer` compare
  source and destination as paths (`src/lib.rs:1003`, `:1048`,
  `from != to`) and ask whether the destination exists with `metadata(to)` (`:1003`,
  `:1051`), which on a case-insensitive APFS volume finds the source itself. Copying `foo`
  to `Foo` (or to `link-to-this-dir/foo`) therefore asks `File Foo exists; overwrite?`, and
  on `yes` removes `to` (`:1061`), which is `foo`, and then `copy_tree(from, to)`
  (`:1068`) fails with no source: the file is gone. A case-only rename of a directory is
  refused instead: `target_is_dir` (`:978-982`) is true for `Foo`, the pair becomes
  `(foo, Foo/foo)`, and R31's check refuses it as a move into its own subdirectory.

Fourth pass (2026-11-22), checked against the code: D10 holds as resolved for links and
for case-only spellings (`same_file`, `src/lib.rs:320-332`, used for the
copy's refusal at `:341`, the existence check at `:1050`, the move into a directory at
`:1028` and the overwrite at `:1101`). Found by reading:

- **D11 (R45, low).** `same_file` compares the two paths `canonicalize` gives, not the
  device and inode R45 names: two hard links of one file are two files to it. A copy onto
  the other link asks to overwrite and, on yes, removes that link and writes the source's
  bytes there, which loses nothing but the link; a rename onto it is a `rename(2)` of one
  file onto itself, which succeeds and leaves both names. No data is lost; the question is
  wrong.
