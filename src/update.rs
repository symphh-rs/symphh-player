//! Self-update from GitHub releases.
//!
//! symphh is one self-contained program file, so an update is a new copy of
//! that file. Each release carries one per system (`symphh-linux-x86_64`,
//! ...) and a `SHA256SUMS` list. The newest release is looked up, its file
//! downloaded to the cache, checked against the list, and then swapped in
//! for the running program: at once when the user asks, otherwise the next
//! time symphh starts.
//!
//! Nothing about the user is sent: only the request for the public release
//! list and the download itself.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const REPOSITORY: &str = "symphh-rs/symphh-player";
pub const RELEASES_PAGE: &str = "https://github.com/symphh-rs/symphh-player/releases";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Where the Windows installer lists sympHH among the installed apps: its
/// `AppId` in `packaging/windows/symphh.iss`, plus Inno Setup's `_is1`.
#[cfg(any(windows, test))]
pub const UNINSTALL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6B0B6C2E-7B1D-4E55-9E0B-5C3F2D0A51A7}_is1";

/// The release file for the system this copy was built for, if releases
/// carry one.
pub fn asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("symphh-linux-x86_64"),
        ("macos", "aarch64") => Some("symphh-macos-arm64"),
        ("windows", "x86_64") => Some("symphh-windows-x86_64.exe"),
        _ => None,
    }
}

/// A version like `1.2.3` or `1.2.3-beta.2`, ordered the way releases are:
/// by number, with a pre-release before the release of the same number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    numbers: [u64; 3],
    pre: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches('v');
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut numbers = [0; 3];
        let mut parts = core.split('.');
        for slot in &mut numbers {
            *slot = parts.next()?.parse().ok()?;
        }
        parts.next().is_none().then_some(Self { numbers, pre })
    }

    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::{Equal, Greater, Less};
        self.numbers.cmp(&other.numbers).then_with(|| match (&self.pre, &other.pre) {
            (None, None) => Equal,
            (None, Some(_)) => Greater,
            (Some(_), None) => Less,
            (Some(a), Some(b)) => compare_pre(a, b),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// `beta.2` against `beta.10`: part by part, numbers as numbers.
fn compare_pre(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) => {
                let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    _ => x.cmp(y),
                };
                if order != std::cmp::Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// A release newer than this copy.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub version: String,
    /// Where this system's program file and the checksum list are. `None`
    /// when the release has no file for this system.
    download: Option<(String, String)>,
}

impl Offer {
    /// Whether symphh can fetch and install this one by itself.
    pub fn installable(&self) -> bool {
        self.download.is_some() && install_target().is_ok()
    }
}

/// The newest release in a reply from the releases list that is newer than
/// `current`. Pre-releases are only offered to someone already on one.
fn newest(reply: &str, current: &str, asset: Option<&str>) -> Result<Option<Offer>> {
    let releases: Vec<Release> = serde_json::from_str(reply).context("reading the list of releases")?;
    let current = Version::parse(current).context("this copy has no readable version")?;
    let best = releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter_map(|release| Some((Version::parse(&release.tag_name)?, release)))
        .filter(|(version, _)| *version > current && (current.is_prerelease() || !version.is_prerelease()))
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(best.map(|(_, release)| {
        let find = |name: &str| release.assets.iter().find(|a| a.name == name).map(|a| a.browser_download_url.clone());
        Offer {
            version: release.tag_name.trim_start_matches('v').to_string(),
            download: asset.and_then(|name| Some((find(name)?, find("SHA256SUMS")?))),
        }
    }))
}

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(concat!("symphh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Ask GitHub whether there is a newer release. Blocking.
pub fn check() -> Result<Option<Offer>> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=20");
    // Development builds can be pointed at a stand-in list, to try the whole
    // update without publishing anything. Release builds always ask GitHub.
    #[cfg(debug_assertions)]
    let url = std::env::var("SYMPHH_UPDATE_URL").unwrap_or(url);
    let reply = agent(20)
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .context("asking GitHub for releases")?
        .body_mut()
        .read_to_string()
        .context("reading GitHub's reply")?;
    newest(&reply, CURRENT, asset_name())
}

/// The checksum a `SHA256SUMS` list gives for a file.
fn listed_checksum(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && sum.len() == 64).then(|| sum.to_lowercase())
    })
}

fn staging_dir() -> Result<PathBuf> {
    let dir = crate::config::cache_dir()?.join("update");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// A downloaded, checked update waiting to be swapped in: its version and file.
pub fn staged() -> Option<(String, PathBuf)> {
    let dir = staging_dir().ok()?;
    let version = std::fs::read_to_string(dir.join("version")).ok()?.trim().to_string();
    let file = dir.join("program");
    let newer = Version::parse(&version)? > Version::parse(CURRENT)?;
    if !newer || !file.is_file() {
        // Left over from an update that has since been installed.
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    Some((version, file))
}

/// Download an offered release and check it against the release's checksum
/// list. Blocking; afterwards `staged()` returns it.
pub fn download(offer: &Offer) -> Result<()> {
    let name = asset_name().context("releases have no build for this system")?;
    let (program_url, sums_url) = offer.download.as_ref().context("this release has no build for this system")?;
    let sums = agent(30).get(sums_url).call()?.body_mut().read_to_string().context("reading the checksum list")?;
    let expected = listed_checksum(&sums, name).context("the checksum list does not mention this build")?;

    let dir = staging_dir()?;
    let partial = dir.join("program.part");
    let _ = std::fs::remove_file(dir.join("version"));
    {
        let mut response = agent(1800).get(program_url).call().context("downloading the update")?;
        let mut reader = response.body_mut().as_reader();
        let mut file = std::fs::File::create(&partial).with_context(|| format!("creating {}", partial.display()))?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; 1 << 16];
        loop {
            let read = reader.read(&mut buffer).context("downloading the update")?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
        }
        file.sync_all()?;
        let actual: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if actual != expected {
            drop(file);
            let _ = std::fs::remove_file(&partial);
            bail!("the downloaded update does not match its checksum, so it was thrown away");
        }
    }
    std::fs::rename(&partial, dir.join("program"))?;
    std::fs::write(dir.join("version"), &offer.version)?;
    Ok(())
}

/// The running program's file, if it is one symphh may replace: not a
/// development build, and in a folder this user can write to. A copy put in
/// place by a system package manager is left to that package manager.
pub fn install_target() -> Result<PathBuf> {
    if std::env::var_os("SYMPHH_NO_UPDATE").is_some() {
        bail!("updates are switched off by SYMPHH_NO_UPDATE");
    }
    let exe = std::env::current_exe().context("finding the running program")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let text = exe.to_string_lossy().replace('\\', "/");
    if text.contains("/target/debug/") || text.contains("/target/release/") {
        bail!("this is a development build");
    }
    let dir = exe.parent().context("the program has no folder")?;
    let probe = dir.join(".symphh-update-check");
    std::fs::write(&probe, b"").with_context(|| format!("{} is not writable", dir.display()))?;
    let _ = std::fs::remove_file(&probe);
    Ok(exe)
}

/// Put `new` in place of the program at `exe`. The old file is moved aside
/// first (a running program can be renamed, even on Windows) and put back if
/// the new one cannot be placed.
fn swap(exe: &Path, new: &Path) -> Result<()> {
    let name = exe.file_name().context("the program has no name")?.to_string_lossy().to_string();
    let incoming = exe.with_file_name(format!("{name}.new"));
    let old = exe.with_file_name(format!("{name}.old"));
    // Copied next to the program first, so the final step is a plain rename.
    std::fs::copy(new, &incoming).with_context(|| format!("copying the update to {}", incoming.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&incoming, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).context("moving the current program aside")?;
    if let Err(err) = std::fs::rename(&incoming, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&incoming);
        return Err(err).context("putting the update in place");
    }
    Ok(())
}

/// Swap in a staged update, if there is one. Returns the program to start
/// in place of this one.
pub fn install_staged() -> Result<Option<PathBuf>> {
    let Some((_, file)) = staged() else { return Ok(None) };
    let exe = install_target()?;
    swap(&exe, &file)?;
    let _ = std::fs::remove_dir_all(staging_dir()?);
    Ok(Some(exe))
}

/// Tidy up after an earlier update: the previous program file, kept only
/// until the new one has started once, and the version Windows lists.
pub fn clean_up() {
    #[cfg(windows)]
    if let Err(err) = list_version() {
        eprintln!("symphh: could not correct the version in the installed apps list: {err:#}");
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(name) = exe.file_name() {
            let _ = std::fs::remove_file(exe.with_file_name(format!("{}.old", name.to_string_lossy())));
        }
    }
}

/// Correct the version in Windows' list of installed apps. The installer
/// wrote it, and an update since then only replaced the program file.
#[cfg(windows)]
fn list_version() -> Result<()> {
    let mut access = windows_registry::CURRENT_USER.options();
    // No entry: this copy did not come from the installer.
    let Ok(entry) = access.read().write().open(UNINSTALL_KEY) else { return Ok(()) };
    let exe = std::env::current_exe()?.canonicalize()?;
    let installed = Path::new(&entry.get_string("InstallLocation")?).canonicalize()?;
    // The entry may be about another copy than this one.
    if exe.parent() == Some(&installed) && entry.get_string("DisplayVersion")? != CURRENT {
        entry.set_string("DisplayVersion", CURRENT)?;
    }
    Ok(())
}

/// Start the program again and leave this copy. Only returns on failure.
pub fn relaunch(exe: &Path) -> Result<()> {
    std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn().context("starting the updated sympHH")?;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_like_releases() {
        let v = |text: &str| Version::parse(text).unwrap();
        assert!(v("0.0.2") > v("0.0.1"));
        assert!(v("0.1.0") > v("0.0.9"));
        assert!(v("v1.0.0") > v("0.9.9"));
        // A pre-release comes before the release of the same number.
        assert!(v("0.0.1") > v("0.0.1-beta"));
        assert!(v("0.0.2-beta") > v("0.0.1"));
        assert!(v("0.0.1-beta.10") > v("0.0.1-beta.2"));
        assert!(v("0.0.1-beta.1") > v("0.0.1-beta"));
        assert_eq!(v("0.0.1-beta"), v("v0.0.1-beta"));
        for bad in ["", "1.2", "1.2.3.4", "one.two.three", "1.2.3-"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    const LIST: &str = r#"[
        {"tag_name": "v0.0.3-beta", "prerelease": true, "assets": []},
        {"tag_name": "v0.0.2", "assets": [
            {"name": "symphh-linux-x86_64", "browser_download_url": "https://example.test/linux"},
            {"name": "SHA256SUMS", "browser_download_url": "https://example.test/sums"}
        ]},
        {"tag_name": "v9.9.9", "draft": true, "assets": []},
        {"tag_name": "latest", "prerelease": true, "assets": [
            {"name": "symphh-linux-x86_64", "browser_download_url": "https://example.test/latest"},
            {"name": "SHA256SUMS", "browser_download_url": "https://example.test/latest-sums"}
        ]},
        {"tag_name": "v0.0.1", "assets": []}
    ]"#;

    #[test]
    fn offers_the_newest_suitable_release() {
        // On a release: the newest release, never a pre-release or a draft.
        let offer = newest(LIST, "0.0.1", Some("symphh-linux-x86_64")).unwrap().unwrap();
        assert_eq!(offer.version, "0.0.2");
        assert_eq!(offer.download, Some(("https://example.test/linux".into(), "https://example.test/sums".into())));
        // On a pre-release: pre-releases count too.
        assert_eq!(newest(LIST, "0.0.1-beta", None).unwrap().unwrap().version, "0.0.3-beta");
        // Up to date.
        assert_eq!(newest(LIST, "0.0.2", None).unwrap(), None);
        assert_eq!(newest(LIST, "0.0.3-beta", None).unwrap(), None);
        // A release with no build for this system is still mentioned, but can't be fetched.
        let offer = newest(LIST, "0.0.1", Some("symphh-macos-arm64")).unwrap().unwrap();
        assert_eq!((offer.version.as_str(), offer.download), ("0.0.2", None));
        assert!(newest("not json", "0.0.1", None).is_err());
    }

    #[test]
    fn finds_a_file_in_a_checksum_list() {
        let sum = "a".repeat(64);
        let list = format!("{}  other-file\n{sum} *symphh-linux-x86_64\nshort  symphh-macos-arm64\n", "b".repeat(64));
        assert_eq!(listed_checksum(&list, "symphh-linux-x86_64"), Some(sum));
        assert_eq!(listed_checksum(&list, "symphh-macos-arm64"), None);
        assert_eq!(listed_checksum(&list, "missing"), None);
    }

    #[test]
    fn swapping_replaces_the_program_and_keeps_the_old_one_aside() {
        let dir = std::env::temp_dir().join(format!("symphh-swap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("symphh"), dir.join("download"));
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("symphh.old")).unwrap(), b"old");
        assert!(!dir.join("symphh.new").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        }
        // A missing download leaves the program alone.
        assert!(swap(&exe, &dir.join("nothing")).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
