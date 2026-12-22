# symphh

A Material-style desktop music player that plays from several sources at once:
folders on your computer, Navidrome and other Subsonic servers, and Jellyfin.
Written in Rust with [GPUI](https://github.com/zed-industries/gpui) and
[GPUI Kit](https://github.com/longbridge/gpui-kit).

![symphh's now-playing page with the queue](docs/screenshot.png)

![symphh's Home page](docs/home.png)

Music and cover art in the screenshots are provided by
[NoCopyrightSounds](https://ncs.io).

This is early software. It is developed and tested on Linux; macOS and Windows
builds are untested.

## What it does

- **One library from many sources.** Albums, artists and search span every
  source you add. Covers are cached locally.
- **Playback** with a queue, shuffle, repeat, seeking and volume. The queue and
  your place in it come back after a restart.
- **Playback options:** a ten-band equaliser with presets, volume levelling
  from ReplayGain, crossfade, gapless playback, speed, balance, mono, a sleep
  timer and stop-after-track.
- **Tracks, liked songs and playlists.** Likes and playlists are kept on your
  computer; they are not synced to a server.
- **Now-playing page** with the queue, lyrics, or the player alone.
- **Lyrics** from files beside local tracks (`.lrc`, `.txt`), embedded tags,
  or your server. Timed lyrics follow the song, and clicking a line seeks to it.
  Chinese, Japanese and Korean lines can show a Latin-script reading, and
  Japanese kanji can carry furigana. For lyrics in other languages, a
  Translate button adds English under each line.
- **Visualiser** in seven styles, fullscreen.
- **Colour** taken from the playing album's cover, or from a palette, with
  light, dark and true-black themes.
- **Desktop integration** on Linux through MPRIS: media keys, shell widgets
  and `playerctl`.
- **Keyboard shortcuts** for everything common. Press Ctrl+/ in the app to
  list them.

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

## Things that go online

Besides your own servers, symphh can contact these outside services.

With **Settings → Library → Fetch missing lyrics and covers** (on by default):

- [lrclib.net](https://lrclib.net) for lyrics, sending a track's title,
  artist, album and length.
- [MusicBrainz](https://musicbrainz.org) and the
  [Cover Art Archive](https://coverartarchive.org) for album covers, sending
  an album's artist and title.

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

symphh is licensed under the GNU General Public License, version 3. See
[LICENSE](LICENSE).

The bundled Rubik and Gabarito fonts are licensed under the SIL Open Font
License; their licence texts are in [assets/fonts](assets/fonts).
