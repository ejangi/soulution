use std::path::PathBuf;

use gpui::{
    App, Application, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowDecorations,
    WindowOptions, prelude::*, px, size,
};

use soulution::storage::config::expand_tilde;
use soulution::ui::EmbeddedAssets;
use soulution::ui::app::{
    CloseWindowAction, DismissDialogAction, NewProblemAction, QuitApp, SaveAction, SoulutionApp,
    TabNextAction, TabPrevAction,
};
use soulution::ui::text_input::bind_text_input_keys;

fn parse_cli_dir() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--dir" {
            if let Some(val) = args.next() {
                return Some(expand_tilde(&PathBuf::from(val)));
            }
        } else if let Some(val) = arg.strip_prefix("--dir=") {
            return Some(expand_tilde(&PathBuf::from(val)));
        }
    }
    None
}

fn main() {
    let cli_dir = parse_cli_dir();

    Application::new()
        .with_assets(EmbeddedAssets)
        .run(move |cx: &mut App| {
            bind_text_input_keys(cx);
            cx.bind_keys([
                KeyBinding::new("secondary-q", QuitApp, None),
                KeyBinding::new("secondary-w", CloseWindowAction, None),
                KeyBinding::new("secondary-n", NewProblemAction, None),
                KeyBinding::new("secondary-s", SaveAction, None),
                KeyBinding::new("tab", TabNextAction, None),
                KeyBinding::new("shift-tab", TabPrevAction, None),
                KeyBinding::new("escape", DismissDialogAction, None),
            ]);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1080.0), px(720.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Soulution".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    app_id: Some("soulution".to_string()),
                    window_decorations: Some(WindowDecorations::Client),
                    focus: true,
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| SoulutionApp::new(window, cx, cli_dir.clone())),
            )
            .expect("Failed to open Soulution window");

            cx.activate(true);
        });
}
