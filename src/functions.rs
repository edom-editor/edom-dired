//! The functions of dired that its users' code calls, exported to the registry by their
//! dired names (edom decision 0184, docs/spec/packages/dired.md R46 to R48): what the
//! package already knows of a dired buffer, read by Rust (`Ed::call`), the control Lisp and
//! Elisp alike. Each acts on the current buffer, as dired's do, and fails with `not-dired`
//! elsewhere.

use std::path::Path;

use edom_api::{here, BufferId, Ed, Effect, Function, Value, WireError, BAD_INPUT};

use crate::{dired_index_at_point, dired_ref, not_dired, Dired, MARK};

/// Whether `value` is true as Lisp reads it: neither nil nor false.
fn truthy(value: Option<&Value>) -> bool {
    !matches!(value, None | Some(Value::Bool(false))) && !value.is_some_and(Value::is_nil)
}

/// Refuse an argument this package does not take, rather than ignore what the caller meant.
fn unsupported(name: &str, args: &[Value], taken: usize) -> Result<(), WireError> {
    match args.iter().skip(taken).position(|a| truthy(Some(a))) {
        Some(n) => Err(WireError::new(
            BAD_INPUT,
            format!("{name}: argument {} is not supported here", taken + n + 1),
        )),
        None => Ok(()),
    }
}

/// `NAME` as dired's functions give it: under the directory, or alone when `local`.
fn file_name(dir: &Path, name: &str, local: bool) -> Value {
    Value::Str(match local {
        true => name.to_owned(),
        false => dir.join(name).to_string_lossy().into_owned(),
    })
}

fn dired_buffer(ed: &Ed) -> Result<BufferId, WireError> {
    let buffer = ed.current_buffer();
    match ed.is_dired(buffer) {
        true => Ok(buffer),
        false => Err(not_dired()),
    }
}

pub(crate) fn define(ed: &mut Ed) -> Result<(), WireError> {
    ed.define_function(
        Function::new(
            "dired-get-marked-files",
            "The files of the current dired buffer marked with *, in the listing's order, or \
             the file on point's line if none is marked (not . or ..), as absolute names; with \
             LOCALP non-nil, as names in the directory. Nil when there is neither. Only LOCALP \
             of dired's arguments is taken.",
            here!(),
        )
        .effect(Effect::Pure)
        .run(|ed, args| {
            unsupported("dired-get-marked-files", args, 1)?;
            let buffer = dired_buffer(ed)?;
            let local = truthy(args.first());
            let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
            let mut names: Vec<&str> = listing
                .entries
                .iter()
                .filter(|e| e.mark == MARK)
                .map(|e| e.name.as_str())
                .collect();
            if names.is_empty() {
                if let Some(index) = dired_index_at_point(ed, buffer)? {
                    let entry = &listing.entries[index];
                    if !entry.is_dot() {
                        names.push(&entry.name);
                    }
                }
            }
            Ok(Value::List(
                names
                    .into_iter()
                    .map(|n| file_name(&listing.dir, n, local))
                    .collect(),
            ))
        }),
    )?;
    ed.define_function(
        Function::new(
            "dired-get-filename",
            "The file on point's line in the current dired buffer, as an absolute name; with \
             LOCALP non-nil, as its name in the directory. Nil on a line that shows no file. \
             On . or .. it fails, unless NO-ERROR-IF-NOT-FILEP is non-nil, when it gives the \
             name.",
            here!(),
        )
        .effect(Effect::Pure)
        .run(|ed, args| {
            unsupported("dired-get-filename", args, 2)?;
            let buffer = dired_buffer(ed)?;
            let local = truthy(args.first());
            let Some(index) = dired_index_at_point(ed, buffer)? else {
                return Ok(Value::nil());
            };
            let listing = dired_ref(ed).buffers.get(&buffer).ok_or_else(not_dired)?;
            let entry = &listing.entries[index];
            if entry.is_dot() && !truthy(args.get(1)) {
                return Err(WireError::new(BAD_INPUT, "Cannot operate on `.' or `..'"));
            }
            Ok(file_name(&listing.dir, &entry.name, local))
        }),
    )?;
    ed.define_function(
        Function::new(
            "dired-current-directory",
            "The directory the current dired buffer lists, as an absolute name ending in a \
             slash. dired's LOCALP is not taken.",
            here!(),
        )
        .effect(Effect::Pure)
        .run(|ed, args| {
            unsupported("dired-current-directory", args, 0)?;
            let buffer = dired_buffer(ed)?;
            let dir = ed.dired_directory(buffer).ok_or_else(not_dired)?;
            let mut text = dir.to_string_lossy().into_owned();
            if !text.ends_with('/') {
                text.push('/');
            }
            Ok(Value::Str(text))
        }),
    )?;
    Ok(())
}
