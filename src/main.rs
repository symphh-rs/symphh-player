#![recursion_limit = "256"]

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
                window_bounds: Some(WindowBounds::centered(None, size(px(1200.), px(800.)), cx)),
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
