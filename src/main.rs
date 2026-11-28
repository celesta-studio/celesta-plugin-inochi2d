//! The Inochi2D plugin's process: Celesta starts it and talks to it over
//! stdin and stdout (see `celesta_plugin::protocol`).

use celesta_plugin_inochi2d::{InochiProvider, PLUGIN};

fn main() {
    if let Err(error) = celesta_plugin::serve(
        &mut InochiProvider::default(),
        PLUGIN,
        env!("CARGO_PKG_VERSION"),
    ) {
        eprintln!("celesta-plugin-inochi2d: {error}");
        std::process::exit(1);
    }
}
