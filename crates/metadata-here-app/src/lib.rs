//! Native desktop app for metadata.
//!
//! The window is a thin shell over [`metadata_here::Engine`]: every inspection and
//! clean runs on the background executor, so the UI thread only lays out.

mod analysis;
mod assets;
mod cli;
#[cfg(test)]
mod end_to_end;
mod instance;
mod integration;
mod pipeline;
mod settings;
mod state;
mod tree;
mod ui;

pub use cli::Command;
pub use ui::Workspace;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use gpui::{App, AppContext, Application, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, actions, px, size};
use metadata_here::{Engine, ExternalTools};

use crate::instance::Launch;
use crate::pipeline::Event;

actions!(
    metadata_here,
    [
        AddFiles,
        SelectAll,
        RemoveSelected,
        SelectNext,
        SelectPrevious,
        CloseSettings,
        OpenSelected,
        RevealSelected,
        CopyPath,
        CleanSelected,
        SaveReport,
        ExportScan
    ]
);

/// Opens the window, or forwards the arguments to the instance already running.
pub fn run() -> ExitCode {
    match Command::parse(std::env::args_os().skip(1)) {
        Command::RegisterContextMenu => report(integration::register(), "The context menu entry is in place."),
        Command::UnregisterContextMenu => report(integration::unregister(), "The context menu entry is gone."),
        Command::Open(paths) => {
            open_window(instance::absolute_paths(paths));
            ExitCode::SUCCESS
        }
    }
}

fn report(result: std::io::Result<()>, done: &str) -> ExitCode {
    match result {
        Ok(()) => {
            println!("{done}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("metadata-here: {error}");
            ExitCode::FAILURE
        }
    }
}

fn open_window(paths: Vec<PathBuf>) {
    let (events, incoming) = flume::unbounded();
    let mut notice = None;
    match instance::acquire(&paths) {
        Ok(Launch::Forwarded) => return,
        Ok(Launch::Primary(listener)) => {
            let events = events.clone();
            instance::serve(listener, move |paths| {
                let _ = events.send(Event::Opened(paths));
            });
        }
        Err(error) => {
            eprintln!("metadata-here: {error}");
            notice = Some("Another copy of metadata is running but did not answer. This window is a second copy.".to_string());
        }
    }

    let engine = match metadata_here::default_engine() {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("metadata-here: reports will not be signed: {error}");
            Engine::builder().handlers(metadata_here::handlers()).tools(ExternalTools::discover()).build()
        }
    };
    let engine = Arc::new(engine);

    let application = Application::new().with_assets(assets::Assets);
    // Finder hands "Open With" documents over as URLs instead of arguments.
    let opened = events.clone();
    application.on_open_urls(move |urls| {
        let paths = instance::paths_from_urls(urls);
        if !paths.is_empty() {
            let _ = opened.send(Event::Opened(paths));
        }
    });
    application.run(move |cx: &mut App| {
        bind_keys(cx);
        // The app's own typeface, so it looks the same on every machine.
        if let Err(error) = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Medium.ttf").as_slice()),
        ]) {
            eprintln!("metadata-here: could not load the bundled font: {error}");
        }
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1080.), px(700.)), cx))),
            // The app draws its own single title bar (see `render_titlebar`).
            titlebar: Some(TitlebarOptions {
                title: Some("metadata".into()),
                appears_transparent: true,
                traffic_light_position: Some(gpui::point(px(14.), px(17.))),
            }),
            window_min_size: Some(size(px(760.), px(520.))),
            ..Default::default()
        };
        let opened =
            cx.open_window(options, |window, cx| cx.new(|cx| Workspace::new(engine, (events, incoming), paths, notice, window, cx)));
        if let Err(error) = opened {
            eprintln!("metadata-here: could not open the window: {error}");
            cx.quit();
            return;
        }
        cx.activate(true);
    });
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-o", AddFiles, None),
        KeyBinding::new("secondary-a", SelectAll, None),
        KeyBinding::new("backspace", RemoveSelected, None),
        KeyBinding::new("delete", RemoveSelected, None),
        KeyBinding::new("down", SelectNext, None),
        KeyBinding::new("up", SelectPrevious, None),
        KeyBinding::new("escape", CloseSettings, None),
        KeyBinding::new("enter", OpenSelected, None),
        KeyBinding::new("secondary-enter", CleanSelected, None),
        KeyBinding::new("secondary-r", RevealSelected, None),
        KeyBinding::new("secondary-shift-c", CopyPath, None),
        KeyBinding::new("secondary-s", SaveReport, None),
        KeyBinding::new("secondary-e", ExportScan, None),
    ]);
}
