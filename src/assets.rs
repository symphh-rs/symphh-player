//! Asset source: GPUI Kit's default component icons plus the extra Lucide icons
//! symphh uses. Add an icon here before using it, or it renders blank.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    MusicIcons,
    [
        House,
        Disc3,
        MicVocal,
        Server,
        HardDrive,
        SkipBack,
        SkipForward,
        Shuffle,
        Repeat,
        Repeat1,
        Timer,
        Volume2,
        VolumeX,
        Gauge,
        ListStart,
        Languages,
        ListMusic,
        Music,
        LayoutGrid,
        List,
        Lock,
        LockOpen,
        RefreshCw,
        RotateCcw,
        SlidersHorizontal,
        Sparkles,
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // The app's own mark, drawn in one colour so the theme can tint it.
        if path == "icons/symphh.svg" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/icons/symphh.svg"))));
        }
        if let Some(bytes) = MusicIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(MusicIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
