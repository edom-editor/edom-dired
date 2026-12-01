//! The crate's integration tests, one module per file, linked into one test binary
//! (`autotests = false` in Cargo.toml): one link and one binary on disk instead of
//! one per file (edom decision 0153).
mod core_auto_revert;
mod core_files;
mod core_this_file;
mod core_use_package;
mod core_use_package_keywords;
mod dired;
mod facade;

/// The packages these tests run with: this one and those it needs (decision 0182).
pub(crate) fn packages() -> Vec<edom_api::package::NativePackage> {
    vec![edom_dired::package()]
}
