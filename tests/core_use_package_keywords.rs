//! use-package's other keywords and what a package manager needs besides (decisions 0080 to
//! 0084), against git repositories made in temporary directories (no network): `#:bind`
//! loading a package from a key, `#:hook` pairs, `#:after`, `#:load-path`, dependencies
//! from a package's manifest (fetched, trusted in one question, loaded first, cycles and old
//! versions refused, kept by `package-autoremove`), a fetch that takes too long (a slow git
//! through the process runner), a failed update that leaves the package as it was and a
//! rollback after it, progress in the echo area, and a call not run late.
//!
//! The tests of edom's `core/tests/use_package_keywords.rs` that need this package's code, moved here when
//! the packages left the edom repository (decision 0182).

use std::path::{Path, PathBuf};
use std::process::Command as Git;
use std::time::{Duration, Instant};

use edom_core::{
    After, CommandSpec, Declaration, Editor, Effect, Grant, GrantKind, KeyChord, KeyOutcome,
    KeySeq, SourceLoc, Value,
};

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("edom-use-pkg-kw-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Git::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(["-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A repository `dir/NAME` whose `NAME.rkt` holds `text`; returns it and its commit.
fn repo(dir: &Path, name: &str, text: &str) -> (PathBuf, String) {
    let src = dir.join(name);
    std::fs::create_dir_all(&src).unwrap();
    git(&src, &["init", "-q"]);
    std::fs::write(src.join(format!("{name}.rkt")), text).unwrap();
    git(&src, &["add", "."]);
    git(&src, &["commit", "-qm", "one"]);
    let commit = git(&src, &["rev-parse", "HEAD"]);
    (src, commit)
}

fn decl(name: &str, src: &Path) -> Declaration {
    Declaration {
        name: name.to_owned(),
        source: Some(src.to_string_lossy().into_owned()),
        ..Declaration::default()
    }
}

fn editor(store: &Path) -> Editor {
    let mut ed = Editor::new();
    // The init file is the owner's, as a fake peer's packages are; use-package's are not.
    ed.set_every_package_owner_for_tests();
    ed.set_package_store(Some(store.to_owned())).unwrap();
    ed
}

fn settle(ed: &mut Editor) {
    let start = Instant::now();
    loop {
        ed.poll_background();
        if !ed.packages_fetching() {
            ed.poll_background();
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "fetch did not finish"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn key(ed: &mut Editor, keys: &str) -> KeyOutcome {
    let keys: KeySeq = keys.parse().expect("key syntax");
    let mut outcome = KeyOutcome::Pending;
    for chord in keys.chords() {
        outcome = ed.handle_key(*chord);
    }
    outcome
}

fn prompt(ed: &Editor) -> String {
    ed.minibuffer()
        .map(|m| m.prompt().to_owned())
        .unwrap_or_default()
}

fn answer(ed: &mut Editor, with: &str) {
    assert!(prompt(ed).starts_with("Trust package"), "{:?}", prompt(ed));
    for c in with.chars() {
        ed.handle_key(KeyChord::char(c));
    }
    key(ed, "RET");
    assert!(ed.minibuffer().is_none());
}

/// The runtime loads `name` (it must be the one load asked for), defining `commands`.
fn runtime_loads(ed: &mut Editor, name: &str, commands: &[&str]) {
    let loads = ed.take_package_loads();
    assert_eq!(
        loads.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        [name]
    );
    for command in commands {
        ed.define_lisp_command(
            CommandSpec {
                name: (*command).to_owned(),
                effect: Effect::Local,
                doc: String::new(),
                source: SourceLoc {
                    file: format!("{name}.rkt"),
                    line: 1,
                },
            },
            name.to_owned(),
        );
    }
    ed.package_loaded(name, Ok(()));
}

fn state(ed: &Editor, name: &str) -> String {
    ed.fetched_info(name).unwrap().state
}

// spec: packages-system/packages#R73
#[test]
fn hook_pairs_run_the_packages_command_and_load_it_first() {
    let dir = temp("hookfn");
    let (src, _) = repo(&dir, "foo", "#lang control\n");
    let store = dir.join("store");
    let mut ed = editor(&store);
    ed.use_package(Declaration {
        hook_fns: vec![("files-changed-hook".into(), "foo-mode".into())],
        ..decl("foo", &src)
    })
    .unwrap();
    assert!(ed.is_lazy_stub("foo-mode"));
    ed.use_packages_init_loaded();
    settle(&mut ed);
    answer(&mut ed, "yes");
    assert!(ed.take_package_loads().is_empty());
    ed.files_changed();
    runtime_loads(&mut ed, "foo", &["foo-mode"]);
    let calls = ed.take_lazy_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    // A mode a hook runs is turned on, in the hook's buffer.
    assert_eq!(calls[0].command, "foo-mode");
    assert_eq!(calls[0].prefix_arg, Some(1));
    assert_eq!(calls[0].buffer, Some(ed.current_buffer()));
    // Once loaded, each run of the hook runs it.
    ed.files_changed();
    assert_eq!(ed.take_lazy_calls().len(), 1);

    // For edom's own packages too.
    let mut own = Editor::new();
    own.register_package(edom_api::host::native(edom_dired::package()));
    own.use_package(Declaration {
        name: "dired".into(),
        hook_fns: vec![("files-changed-hook".into(), "auto-fill-mode".into())],
        ..Declaration::default()
    })
    .unwrap();
    own.use_packages_init_loaded();
    own.files_changed();
    let calls = own.take_lazy_calls();
    assert_eq!(calls.len(), 1);
    let outcome = own.run_lazy_call(calls[0].clone());
    assert!(matches!(outcome, KeyOutcome::Ran { .. }), "{outcome:?}");

    // As the control Lisp sends them.
    let d = edom_core::declaration_of(
        &[
            Value::Str("foo".into()),
            Value::Str("github:me/foo".into()),
            Value::Str(String::new()),
            Value::Str(String::new()),
            Value::nil(),
            Value::nil(),
            Value::nil(),
            Value::List(vec![
                Value::List(vec![
                    Value::Str("prog-mode-hook".into()),
                    Value::Str("foo-mode".into()),
                ]),
                Value::Str("after-save-hook".into()),
            ]),
            Value::Bool(false),
            Value::Str("init.rkt:3".into()),
            Value::Str(String::new()),
            Value::List(vec![
                Value::Str(":any".into()),
                Value::Str("bar".into()),
                Value::List(vec![Value::Str("x".into()), Value::Str("y".into())]),
            ]),
            Value::List(vec![Value::List(vec![
                Value::Str("global".into()),
                Value::Str("C-c f".into()),
                Value::Str("foo-do".into()),
            ])]),
        ],
        None,
    )
    .unwrap();
    assert_eq!(
        d.hook_fns,
        [("prog-mode-hook".to_owned(), "foo-mode".to_owned())]
    );
    assert_eq!(d.hooks, ["after-save-hook"]);
    assert_eq!(
        d.after,
        Some(After::Any(vec![
            After::Package("bar".into()),
            After::All(vec![After::Package("x".into()), After::Package("y".into())])
        ]))
    );
    assert_eq!(d.binds[0].command, "foo-do");
}

// spec: packages-system/packages#R66
#[test]
fn after_holds_a_package_until_the_others_have_loaded() {
    let dir = temp("after");
    let (foo_src, _) = repo(&dir, "foo", "#lang control\n");
    let (bar_src, _) = repo(&dir, "bar", "#lang control\n");
    let store = dir.join("store");
    let mut ed = editor(&store);
    ed.use_package(Declaration {
        after: Some(After::All(vec![After::Package("bar".into())])),
        ..decl("foo", &foo_src)
    })
    .unwrap();
    ed.use_package(Declaration {
        commands: vec!["bar-do".into()],
        ..decl("bar", &bar_src)
    })
    .unwrap();
    ed.use_packages_init_loaded();
    settle(&mut ed);
    answer(&mut ed, "yes");
    ed.poll_background();
    answer(&mut ed, "yes");
    // Trusted, but bar has not loaded: foo waits.
    assert!(ed.take_package_loads().is_empty());
    assert!(
        state(&ed, "foo").contains("waits for (:all bar)"),
        "{}",
        state(&ed, "foo")
    );
    ed.run_command("bar-do", None);
    runtime_loads(&mut ed, "bar", &["bar-do"]);
    // bar loaded: foo goes on.
    runtime_loads(&mut ed, "foo", &[]);
    assert_eq!(state(&ed, "foo"), "loaded");

    // (:any ...) with a package edom has.
    let mut any = editor(&store);
    let content = ed.fetched_info("foo").unwrap().content.unwrap();
    any.grant(Grant::new("foo", GrantKind::Code, content), true);
    any.register_package(edom_api::host::native(edom_dired::package()));
    any.use_package(Declaration {
        after: Some(After::Any(vec![
            After::Package("nosuch".into()),
            After::Package("edom-dired".into()),
        ])),
        ..decl("foo", &foo_src)
    })
    .unwrap();
    any.use_packages_init_loaded();
    settle(&mut any);
    assert!(any.package_trusted("foo"), "trusted with yes before");
    runtime_loads(&mut any, "foo", &[]);
}
