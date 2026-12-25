#![recursion_limit = "256"]
// A released Windows build is a window, not a console program.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod backdrop;
mod config;
mod drawing;
mod library;
mod material;
mod media;
mod player;
mod romanize;
mod scroll;
mod secrets;
mod sources;
mod update;
mod visualizer;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

/// The app's name to the operating system. Windows groups taskbar buttons by
/// it, and finds the name and icon for the media controls through the Start
/// menu shortcut that carries the same one. macOS has it in `Info.plist`.
const APP_IDENTITY: &str = "io.github.symphh-rs.symphh";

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
            // Windows wants to know before the first window opens.
            cx.set_app_identity(APP_IDENTITY, "sympHH");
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

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` attribute of its own.
    use super::{APP_IDENTITY, update};

    /// The installer and the app name the same things in two places.
    #[test]
    fn the_installer_agrees_with_the_app() {
        let installer = include_str!("../packaging/windows/symphh.iss");
        let shortcuts: Vec<&str> = installer.lines().filter(|line| line.starts_with(r#"Name: "{auto"#)).collect();
        assert_eq!(shortcuts.len(), 2, "the Start menu and desktop shortcuts");
        for shortcut in shortcuts {
            assert!(shortcut.contains(r##"AppUserModelID: "{#AppIdentity}""##), "{shortcut}");
        }
        assert!(installer.contains(&format!(r##"#define AppIdentity "{APP_IDENTITY}""##)));
        let app_id = installer.lines().find_map(|line| line.strip_prefix("AppId={")).expect("the installer has an AppId");
        assert!(update::UNINSTALL_KEY.ends_with(&format!(r"\{app_id}_is1")), "{app_id}");

        assert!(include_str!("../packaging/macos/Info.plist").contains(&format!("<string>{APP_IDENTITY}</string>")));
    }
}
