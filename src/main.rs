#![recursion_limit = "256"]
// A released Windows build is a window, not a console program.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod config;
mod library;
mod material;
mod media;
mod player;
mod romanize;
mod secrets;
mod sources;
mod update;
mod visualizer;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

fn main() {
    // An update downloaded last time is swapped in before anything opens.
    update::clean_up();
    if config::load_settings().auto_update {
        match update::install_staged() {
            Ok(Some(exe)) => {
                if let Err(err) = update::relaunch(&exe) {
                    eprintln!("symphh: {err:#}");
                }
            }
            Ok(None) => {}
            Err(err) => eprintln!("symphh: could not install the downloaded update: {err:#}"),
        }
    }
    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            cx.text_system()
                .add_fonts(vec![
                    include_bytes!("../assets/fonts/Rubik-Regular.ttf").as_slice().into(),
                    include_bytes!("../assets/fonts/Rubik-Medium.ttf").as_slice().into(),
                    include_bytes!("../assets/fonts/Rubik-SemiBold.ttf").as_slice().into(),
                    include_bytes!("../assets/fonts/Gabarito-Regular.ttf").as_slice().into(),
                    include_bytes!("../assets/fonts/Gabarito-Medium.ttf").as_slice().into(),
                    include_bytes!("../assets/fonts/Gabarito-SemiBold.ttf").as_slice().into(),
                ])
                .expect("bundled fonts load");
            app::bind_keys(cx);
            let settings = config::load_settings();
            material::set_source(settings.palette, settings.color_style, settings.theme, None, cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, window_size(), cx)),
                window_min_size: Some(size(px(960.), px(600.))),
                app_id: Some("symphh".into()),
                titlebar: Some(TitlebarOptions {
                    title: Some("sympHH".into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| app::Shell::new(settings, window, cx)))
                .detach_and_log_err(cx);
        });
}

/// The size the window opens at. Development builds can set another with
/// `SYMPHH_WINDOW=1920x1080`, for taking screenshots.
fn window_size() -> Size<Pixels> {
    #[cfg(debug_assertions)]
    if let Some((w, h)) = std::env::var("SYMPHH_WINDOW").ok().as_deref().and_then(|v| v.split_once('x')) {
        if let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>()) {
            return size(px(w), px(h));
        }
    }
    size(px(1200.), px(800.))
}
