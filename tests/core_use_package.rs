//! `use-package` (decision 0065): packages fetched with git from a local repository made in a
//! temporary directory (no network), at their pin; the lock file; nothing runs before the
//! owner trusts the content; trust pinned to the content hash; grants held to the
//! declaration; lazy loading on the first command or hook; built-in packages configured by
//! the same form; disable and delete.
//!
//! The tests of edom's `core/tests/use_package.rs` that need this package's code, moved here when
//! the packages left the edom repository (decision 0182).

use std::path::{Path, PathBuf};

use edom_core::{Declaration, Editor};

/// A fresh directory for one test.
fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("edom-use-package-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn editor(store: &Path) -> Editor {
    let mut ed = Editor::new();
    ed.set_package_store(Some(store.to_owned())).unwrap();
    ed
}

// spec: packages-system/packages#R33, packages-system/packages#R34, packages-system/packages#R80
#[test]
fn one_form_configures_and_disables_a_built_in_package() {
    let dir = temp("builtin");
    let mut ed = editor(&dir.join("store"));
    ed.register_package(edom_api::host::native(edom_dired::package()));
    assert!(ed.package_enabled("edom-dired"));
    ed.use_package(Declaration {
        name: "dired".into(),
        disabled: true,
        ..Declaration::default()
    })
    .unwrap();
    assert!(!ed.package_enabled("edom-dired"));
    // Fetching flags are for fetched packages.
    let refused = ed
        .use_package(Declaration {
            name: "dired".into(),
            pin: Some("v1".into()),
            ..Declaration::default()
        })
        .unwrap_err();
    assert!(
        refused.message.contains("#:pin is for a package fetched"),
        "{refused}"
    );
    let refused = ed
        .use_package(Declaration {
            name: "edom-dired".into(),
            source: Some("github:me/dired".into()),
            ..Declaration::default()
        })
        .unwrap_err();
    assert!(refused.message.contains("built into edom"), "{refused}");
    // reload-init without #:disabled: back on.
    ed.use_packages_init_loaded();
    ed.forget_lisp();
    ed.use_package(Declaration {
        name: "dired".into(),
        ..Declaration::default()
    })
    .unwrap();
    ed.use_packages_init_loaded();
    assert!(ed.package_enabled("edom-dired"));
    // An unknown name with no source says so once the init has loaded.
    ed.use_package(Declaration {
        name: "nosuch".into(),
        ..Declaration::default()
    })
    .unwrap();
    ed.forget_lisp();
    ed.use_package(Declaration {
        name: "nosuch".into(),
        ..Declaration::default()
    })
    .unwrap();
    ed.use_packages_init_loaded();
    let message = ed.message().unwrap_or_default().to_owned();
    assert!(
        message.contains("no #:source says where to fetch it"),
        "{message}"
    );
}
