<p align="center"><img src="assets/symphh.svg" alt="" width="112"></p>

<h1 align="center">sympHH</h1>

A Material-style desktop music player that plays from several sources at once:
folders on your computer, Navidrome and other Subsonic servers, and Jellyfin.
Written in Rust with [GPUI](https://github.com/zed-industries/gpui) and
[GPUI Kit](https://github.com/longbridge/gpui-kit).

![sympHH's Home page with a track playing](docs/home.png)

![The now-playing page in Focus mode](docs/player.png)

![Timed Japanese lyrics with furigana above, a romanised reading below and an English translation](docs/lyrics.png)

The visualiser comes in twelve styles:

<table>
  <tr>
    <td align="center" width="33%"><img src="docs/visualisers/ring.jpg" alt="The Ring visualiser: a closed curve around the album cover"><br>Ring</td>
    <td align="center" width="33%"><img src="docs/visualisers/spokes.jpg" alt="The Spokes visualiser: separate spokes around the album cover"><br>Spokes</td>
    <td align="center" width="33%"><img src="docs/visualisers/halo.jpg" alt="The Halo visualiser: shapes in the cover's colours bursting out from behind it"><br>Halo</td>
  </tr>
  <tr>
    <td align="center" width="33%"><img src="docs/visualisers/bars.jpg" alt="The Bars visualiser"><br>Bars</td>
    <td align="center" width="33%"><img src="docs/visualisers/line.jpg" alt="The Line visualiser"><br>Line</td>
    <td align="center" width="33%"><img src="docs/visualisers/fill.jpg" alt="The Fill visualiser"><br>Fill</td>
  </tr>
  <tr>
    <td align="center" width="33%"><img src="docs/visualisers/wave.jpg" alt="The Wave visualiser: the sound's own waveform around a centre line"><br>Wave</td>
    <td align="center" width="33%"><img src="docs/visualisers/ridges.jpg" alt="The Ridges visualiser: lines behind lines, moving into the distance"><br>Ridges</td>
    <td align="center" width="33%"><img src="docs/visualisers/dots.jpg" alt="The Dots visualiser: a field of dots that swell with the sound"><br>Dots</td>
  </tr>
  <tr>
    <td align="center" width="33%"><img src="docs/visualisers/led.jpg" alt="The LED visualiser: the lights of a hi-fi's level meter"><br>LED</td>
    <td align="center" width="33%"><img src="docs/visualisers/ascii-bars.jpg" alt="The ASCII bars visualiser"><br>ASCII bars</td>
    <td align="center" width="33%"><img src="docs/visualisers/ascii-line.jpg" alt="The ASCII line visualiser"><br>ASCII line</td>
  </tr>
</table>

Music and cover art in the screenshots are provided by
[NoCopyrightSounds](https://ncs.io). The lyrics screenshot uses a made-up
demo song, with its translation from MyMemory.

This is early software. It is developed and tested on Linux; the Windows build
is untested and there is no macOS build yet.

## What it does

- **One library from many sources.** Albums, artists and search span every
  source you add. Covers are cached locally.
- **Playback** with a queue, shuffle, repeat, seeking and volume. The queue and
  your place in it come back after a restart.
- **Playback options:** a ten-band equaliser with presets, volume levelling
  from ReplayGain, crossfade, gapless playback, speed, balance, mono, a sleep
  timer and stop-after-track.
- **Tracks, liked songs and playlists.** Likes and the playlists you make in
  sympHH are kept on your computer; they are not synced to a server. Playlists
  kept on a Navidrome or other Subsonic server, smart playlists included, are
  listed as the server has them; they can be played but not changed.
- **Now-playing page** with the queue, lyrics, or the player alone.
- **Lyrics** from files beside local tracks (`.lrc`, `.txt`), embedded tags,
  or your server. Timed lyrics follow the song, and clicking a line seeks to it.
  Chinese, Japanese and Korean lines can show a Latin-script reading, and
  Japanese kanji can carry furigana. For lyrics in other languages, a
  Translate button adds English under each line.
- **Visualiser** in twelve styles, fullscreen.
- **Colour** taken from the playing album's cover, or from a palette, with
  light, dark and true-black themes.
- **Desktop integration** on Linux through MPRIS: media keys, shell widgets
  and `playerctl`.
- **Keyboard shortcuts** for everything common. Press Ctrl+/ in the app to
  list them.

## Install

Download the installer for your system from the
[latest release](https://github.com/symphh-rs/symphh-player/releases).

- **Linux** (x86_64): unpack the `.tar.gz` and run `./install.sh`. It
  installs for your user only, into `~/.local`, and adds sympHH to the
  applications menu. `./install.sh --uninstall` removes it.
- **Arch Linux**: install
  [symphh-bin](https://aur.archlinux.org/packages/symphh-bin) from the AUR, for
  example with `yay -S symphh-bin`. It is updated through the AUR.
- **Windows** (x86_64): run the `-setup.exe`. It installs for your user only
  and needs no administrator rights.
- **macOS** (Apple silicon): open the `.dmg` and drag sympHH to Applications.
  The app is not signed with an Apple developer certificate, so the first
  time you have to right-click it and choose Open.

### Latest build

Every change to the code is built as well. These links never change and always
give the newest build:
[Linux](https://github.com/symphh-rs/symphh-player/releases/download/latest/symphh-latest-linux-x86_64.tar.gz),
[Windows](https://github.com/symphh-rs/symphh-player/releases/download/latest/symphh-latest-windows-x86_64-setup.exe),
[macOS](https://github.com/symphh-rs/symphh-player/releases/download/latest/symphh-latest-macos-arm64.dmg).
They may have bugs that the numbered versions don't, and update themselves only
to the next numbered version.

### Updates

An installed copy updates itself. When it starts it asks GitHub for the
newest release, downloads the new program file in the background, checks it
against the release's SHA-256 list, and swaps it in the next time sympHH
starts — or right away if you press **Restart to update**. Turn this off
under **Settings → Library → Update automatically**.

A copy that can't replace its own file (one built from source, or installed
somewhere your user can't write) only tells you a newer version exists.

## Build and run

You need a recent stable Rust toolchain. On Linux you also need the usual
development packages for Wayland or X11, Vulkan, fontconfig, ALSA and D-Bus.

```bash
cargo run --release
```

The first build takes a while and downloads a Japanese dictionary (IPADIC)
that is compiled into the app for lyric readings.

## Adding music

Open **Sources** and choose **Add folder** or **Add server**.

- Your password is used once to sign in and is never saved. Only a sign-in
  token is kept, in the system keychain, or in a file only you can read if no
  keychain is available.
- Remote tracks are downloaded in full before they play.
- The switch beside a source hides its songs everywhere, without removing it.
  Likes and playlists come back with it when you switch it on again.

## Things that go online

Besides your own servers, sympHH can contact these outside services.

With **Settings → Library → Fetch missing lyrics and covers** (on by default):

- [lrclib.net](https://lrclib.net) for lyrics, sending a track's title,
  artist, album and length.
- [Apple's music catalogue](https://itunes.apple.com), when lrclib.net has
  no timed lyrics for the song, for its original title if yours is a
  translated one. Sends the title and artist.
- [MusicBrainz](https://musicbrainz.org) and the
  [Cover Art Archive](https://coverartarchive.org) for album covers, sending
  an album's artist and title.

With **Settings → Library → Update automatically** (on by default):

- [GitHub](https://github.com/symphh-rs/symphh-player/releases) for the list
  of releases and the update itself. Nothing about you or your library is
  sent.

Only when you press **Translate to English** on the lyrics panel:

- [lrclib.net](https://lrclib.net) is searched by title and artist for an
  English version of the song's lyrics.
- If none lines up with the original,
  [MyMemory](https://mymemory.translated.net) machine-translates the lyric
  lines. Each song is sent once and cached; the free allowance is about
  5,000 characters a day.

## Where things are kept

On Linux, settings, sources and the saved queue are in `~/.config/symphh`,
and cached covers are in `~/.cache/symphh`.

## Licence

sympHH is licensed under the GNU General Public License, version 3. See
[LICENSE](LICENSE).

The bundled Rubik and Gabarito fonts are licensed under the SIL Open Font
License; their licence texts are in [assets/fonts](assets/fonts).
