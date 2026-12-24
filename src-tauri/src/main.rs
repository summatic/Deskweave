#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if !deskweave_lib::reader::serve_if_asked() {
        deskweave_lib::run()
    }
}
