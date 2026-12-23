// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // A second copy of the app reads one document and exits. See content.rs.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == tidy_lib::content::FLAG) {
        if let Some(path) = args.next() {
            tidy_lib::content::print_document(path.as_ref());
        }
        return;
    }
    tidy_lib::run()
}
