use super::{Report, Unavailable};
use serde_json::{json, Map, Value};
use std::{ffi::CStr, ptr::null_mut};

const GTK: &CStr = c"libgtk-3.so.0";
const WEBKIT: &CStr = c"libwebkit2gtk-4.1.so.0";

type GtkInitCheck =
    unsafe extern "C" fn(*mut libc::c_int, *mut *mut *mut libc::c_char) -> libc::c_int;
type WebkitVersion = unsafe extern "C" fn() -> libc::c_uint;

// GTK installs process-wide callbacks during initialization. Keep the libraries
// loaded until OS process teardown rather than dlclose code behind those callbacks.
struct Library(*mut libc::c_void);

impl Library {
    fn open(name: &CStr) -> Result<Self, LoadError> {
        unsafe { libc::dlerror() };
        let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            return Err(LoadError::new(loader_error()));
        }
        Ok(Self(handle))
    }

    fn symbol(&self, name: &CStr) -> Result<*mut libc::c_void, String> {
        unsafe { libc::dlerror() };
        let address = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        let error = unsafe { libc::dlerror() };
        if !error.is_null() {
            return Err(format!(
                "symbol {}: {}",
                name.to_string_lossy(),
                diagnostic(error)
            ));
        }
        if address.is_null() {
            return Err(format!(
                "symbol {} has a null address",
                name.to_string_lossy()
            ));
        }
        Ok(address)
    }
}

fn diagnostic(error: *const libc::c_char) -> String {
    // libdl owns a NUL-terminated diagnostic valid until the next loader call on
    // this thread. Copy it before making another call, and bound reported text.
    unsafe { CStr::from_ptr(error) }
        .to_string_lossy()
        .chars()
        .take(4096)
        .collect()
}

fn loader_error() -> String {
    let error = unsafe { libc::dlerror() };
    if error.is_null() {
        "loader failed without a diagnostic".into()
    } else {
        diagnostic(error)
    }
}

#[derive(Debug)]
struct LoadError {
    missing_library: bool,
    message: String,
}

impl LoadError {
    fn new(message: String) -> Self {
        // Fail closed on unrecognized, malformed, incompatible or permission-
        // denied libraries. Only a missing library (including a dependency) is
        // ordinary unavailability. These cover glibc and musl loader diagnostics.
        let missing_library = message
            .contains("cannot open shared object file: No such file or directory")
            || (message.starts_with("Error loading shared library ")
                && message.contains(": No such file or directory"));
        Self {
            missing_library,
            message,
        }
    }
}

fn open(name: &CStr) -> Result<Result<Library, Report>, String> {
    match Library::open(name) {
        Ok(library) => Ok(Ok(library)),
        Err(error) if error.missing_library => Ok(Err(Report::unavailable(
            Unavailable::WebkitUnavailable,
            Map::from_iter([
                ("platform".into(), json!("linux")),
                ("stage".into(), json!("dlopen")),
                ("library".into(), json!(name.to_string_lossy())),
                ("loaderError".into(), json!(error.message)),
            ]),
        ))),
        Err(error) => Err(format!(
            "load {}: {}",
            name.to_string_lossy(),
            error.message
        )),
    }
}

pub(super) fn probe() -> Result<Report, String> {
    let gtk = match open(GTK)? {
        Ok(library) => library,
        Err(report) => return Ok(report),
    };
    let webkit = match open(WEBKIT)? {
        Ok(library) => library,
        Err(report) => return Ok(report),
    };
    // Resolve every required symbol before calling any foreign function. These
    // signatures are the GTK 3 and WebKitGTK 4.1 C APIs, not guessed Rust ABIs.
    let init: GtkInitCheck = unsafe { std::mem::transmute(gtk.symbol(c"gtk_init_check")?) };
    let major: WebkitVersion =
        unsafe { std::mem::transmute(webkit.symbol(c"webkit_get_major_version")?) };
    let minor: WebkitVersion =
        unsafe { std::mem::transmute(webkit.symbol(c"webkit_get_minor_version")?) };
    let micro: WebkitVersion =
        unsafe { std::mem::transmute(webkit.symbol(c"webkit_get_micro_version")?) };
    let version = unsafe { (major(), minor(), micro()) };
    if version.0 == 0 {
        return Err("WebKitGTK returned an invalid zero major version".into());
    }
    // Unlike checking DISPLAY/WAYLAND_DISPLAY, GTK actually attempts a display
    // connection. With null arguments it cannot consume the probe's CLI args.
    let connected = unsafe { init(null_mut(), null_mut()) } != 0;
    let details: Map<String, Value> = Map::from_iter([
        ("platform".into(), json!("linux")),
        ("gtkLibrary".into(), json!(GTK.to_string_lossy())),
        ("webkitLibrary".into(), json!(WEBKIT.to_string_lossy())),
        (
            "webkitVersion".into(),
            json!({"major": version.0, "minor": version.1, "micro": version.2}),
        ),
        ("gtkInitCheck".into(), json!(connected)),
        ("webviewCreated".into(), json!(false)),
    ]);
    if connected {
        Ok(Report::confirmed(details))
    } else {
        Ok(Report::unavailable(
            Unavailable::DesktopUnavailable,
            details,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_missing_libraries_are_classified_as_unavailable() {
        for message in [
            "libgtk-3.so.0: cannot open shared object file: No such file or directory",
            "libdependency.so: cannot open shared object file: No such file or directory",
            "Error loading shared library libgtk-3.so.0: No such file or directory",
        ] {
            assert!(LoadError::new(message.into()).missing_library);
        }
        for message in [
            "libgtk-3.so.0: invalid ELF header",
            "libgtk-3.so.0: wrong ELF class: ELFCLASS32",
            "libgtk-3.so.0: cannot open shared object file: Permission denied",
            "libwebkit2gtk-4.1.so.0: undefined symbol: something",
            "loader failed without a diagnostic",
            "unrecognized loader diagnostic",
        ] {
            assert!(!LoadError::new(message.into()).missing_library);
        }
    }
}
