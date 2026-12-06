//! Native entry point for the Statera GPU cockpit (`--html` exports static HTML).

#![forbid(unsafe_code)]

fn main() {
    statera_ui::start();
}
