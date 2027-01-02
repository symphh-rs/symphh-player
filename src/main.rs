#![recursion_limit = "256"]
// A released Windows build is a window, not a console program.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod backdrop;
mod covers;
mod drawing;
mod equal;
mod graph;
mod kept;
mod material;
mod media;
mod now_playing;
mod order;
mod outputs;
mod own;
mod painter;
mod scroll;
mod settings_search;
mod sorting;
mod update;
mod window_place;

// The engine is a crate of its own. Brought in here, its modules keep the
// `crate::` paths the rest of the program names them by.
use symphh_engine::{
    artist, audio_info, channels, config, dictionary, history, home, library, player, program, resample,
    romanize, scrobble, secrets, sources, visualizer, words,
};

use gpui_kit::component::TitleBar;
use gpui_kit::*;

/// The app's name to the operating system. Windows groups taskbar buttons by
/// it, and finds the name and icon for the media controls through the Start
/// menu shortcut that carries the same one. macOS has it in `Info.plist`.
const APP_IDENTITY: &str = "io.github.symphh-rs.symphh";

/// Where the copy of GPUI's Windows part kept in `vendor` reads how much
/// smaller or larger than the screen's own scale to draw.
const INTERFACE_SCALE: &str = "SYMPHH_INTERFACE_SCALE";

/// Have the system's allocator give large blocks of memory back when they
/// are freed.
///
/// glibc hands out a block above a threshold as memory of its own, which
/// goes back to the system when it is freed. But each time such a block is
/// freed it raises that threshold, up to 32 MB, and blocks below it come out
/// of pools that it keeps for good, one for every thread. A song from a
/// server is downloaded into one block by whichever thread is free, so after
/// a few songs each thread's pool held a song's worth of memory that nothing
/// used: hundreds of megabytes together. A threshold that has been set stays
/// where it is. At this one a song and an unpacked cover are each a block of
/// their own.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_large_blocks_back() {
    use std::ffi::c_int;
    const M_MMAP_THRESHOLD: c_int = -3;
    unsafe extern "C" {
        fn mallopt(param: c_int, value: c_int) -> c_int;
    }
    // SAFETY: it sets one number inside the allocator, before any other thread exists.
    unsafe {
        mallopt(M_MMAP_THRESHOLD, 256 * 1024);
    }
}

fn main() {
    // Before anything else of the engine is used.
    say_who_is_asking();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    give_large_blocks_back();
    // Only Windows has a way to be told, and it reads this once, when the
    // first window is made.
    if cfg!(windows) {
        say_interface_scale(config::load_settings().interface_scale());
    }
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
            material::set_source(material::Source::Palette(settings.palette), settings.color_style, settings.theme, None, cx);

            let (bounds, display) = window_bounds(cx);
            let options = WindowOptions {
                window_bounds: Some(bounds),
                display_id: display,
                window_min_size: Some(window_place::LEAST),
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

/// Tell the engine what program this is and which version of it, for the
/// servers and sites it asks things of: without this they are told the
/// engine's own version.
fn say_who_is_asking() {
    program::set_client("symphh", env!("CARGO_PKG_VERSION"));
}

/// Put the chosen interface size where the window will read it, or take
/// away what is there: a copy started by this one, as after an update,
/// would otherwise go on drawing at the size this one was started with.
fn say_interface_scale(scale: Option<f32>) {
    // SAFETY: called first thing in `main`, when nothing else runs yet, so
    // nobody reads the environment meanwhile.
    unsafe {
        match scale {
            Some(scale) => std::env::set_var(INTERFACE_SCALE, scale.to_string()),
            None => std::env::remove_var(INTERFACE_SCALE),
        }
    }
}

/// A size for development builds, for taking screenshots:
/// `SYMPHH_WINDOW=1920x1080`.
fn size_asked() -> Option<Size<Pixels>> {
    let asked = std::env::var("SYMPHH_WINDOW").ok().filter(|_| cfg!(debug_assertions))?;
    let (width, height) = asked.split_once('x')?;
    Some(size(px(width.parse().ok()?), px(height.parse().ok()?)))
}

/// Where the window opens, and on which screen: where it was, if that is
/// remembered, and else in the middle.
fn window_bounds(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let asked = size_asked();
    let own = own::Own::at_start();
    let Some(place) = own.window.filter(|_| own.keeps_window && asked.is_none()) else {
        return (WindowBounds::centered(None, asked.unwrap_or(window_place::USUAL), cx), None);
    };
    let displays = cx.displays();
    let screens: Vec<_> = displays.iter().map(|display| display.visible_bounds()).collect();
    // Wayland does not say which one is the main one. The place does not count
    // there, and the largest lets the window be as large as it was.
    let main = cx.primary_display().map(|main| main.id());
    let main = displays.iter().position(|display| Some(display.id()) == main).unwrap_or_else(|| {
        let area = |n: &usize| f32::from(screens[*n].size.width) * f32::from(screens[*n].size.height);
        (0..screens.len()).max_by(|a, b| area(a).total_cmp(&area(b))).unwrap_or(0)
    });
    let (bounds, screen) = place.opens_at(&screens, main);
    let bounds = if place.maximised { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) };
    (bounds, screen.map(|n| displays[n].id()))
}

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` attribute of its own.
    use super::{APP_IDENTITY, INTERFACE_SCALE, program, say_interface_scale, say_who_is_asking, update};

    #[test]
    fn full_size_takes_an_earlier_size_out_of_the_environment() {
        say_interface_scale(Some(0.8));
        assert_eq!(std::env::var(INTERFACE_SCALE).as_deref(), Ok("0.8"));
        // Set back to 100%, then restarted by the running copy.
        say_interface_scale(None);
        assert!(std::env::var_os(INTERFACE_SCALE).is_none());
    }

    /// What lyric and cover sites, the dictionary's download and Jellyfin
    /// are told is asking. No other test of the program's gives this setting.
    #[test]
    fn servers_are_told_the_programs_name_and_version() {
        say_who_is_asking();
        assert_eq!(program::user_agent(), concat!("symphh/", env!("CARGO_PKG_VERSION")));
    }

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
