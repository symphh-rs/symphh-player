<p align="center"><img src="assets/symphh.svg" alt="" width="112"></p>

<h1 align="center">sympHH</h1>

A Material-style desktop music player that plays from folders on your computer,
Navidrome and other Subsonic servers, and Jellyfin, one at a time or together.
Written in Rust with [GPUI](https://github.com/zed-industries/gpui) and
[GPUI Kit](https://github.com/longbridge/gpui-kit).
Its engine (sources, library, lyrics and sound) is in a repository of its own,
[symphh-engine](https://github.com/symphh-rs/symphh-engine).

![sympHH's Home page with a track playing](docs/home.png)

![The now-playing page in Focus mode](docs/player.png)

![Timed Japanese lyrics with furigana above, a romanised reading below and an English translation](docs/lyrics.png)

The visualiser comes in 24 styles. Twelve of them:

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

And twelve more: Mirror, Burst, Strings, Matrix and Text wave; Aurora, Ribbons,
Horizon, Skyline and Fireworks, which fill the whole window; and Warp and
Orbits around the cover.

Music and cover art in the screenshots are provided by
[NoCopyrightSounds](https://ncs.io). The lyrics screenshot uses a made-up
demo song, with its translation from MyMemory.

This is early software. It is developed and tested on Linux; the Windows build
is untested and there is no macOS build yet.

## What it does

- **One source at a time, or all together.** The title bar names the source
  that is shown and switches to another, while the music goes on. With Multiple
  sources on, albums, artists and search span every source you add, and one
  search finds artists, albums and songs. The library is there at once when the
  app opens, also while a server is out of reach. Covers are cached locally.
  Tracks, albums and artists can each be sorted in several ways, either way
  round, and stay as you sorted them.
- **Playback** with a queue, shuffle, repeat, seeking and volume. Shuffle can
  play every song once before one comes again. Songs in the queue are dragged
  into order, what follows can be cleared and brought back, and the queue saved
  as a playlist. The queue and your place in it come back after a restart. It
  plays MP3, AAC, FLAC, Vorbis, Opus and WAV.
- **Equaliser:** ten sliders with presets, or parametric with bands at any
  frequency that you drag on the curve. It takes profiles for thousands of
  headphones from [AutoEq](https://github.com/jaakkopasanen/AutoEq), or one
  from a file for Equalizer APO, keeps your own curves, and can keep a
  separate one for each output.
- **Playback options:** volume levelling from ReplayGain, crossfade that can
  leave albums whole, gapless playback, short fades when you pause, skip or
  jump, speed with or without a change of pitch, another key at the same tempo,
  bass and treble, balance, stereo width, crossfeed for headphones, mono, a
  sleep timer that can fade out, and stop-after-track.
  The music can pause when your headphones come out, go on with other songs when
  the queue ends, and start with the app. A click on a song plays its list from
  there, only the song, or puts it next. Levelling has a pre-amp, and a level
  for songs without ReplayGain data.
  Songs at another sample rate than the output's are converted by a proper
  resampler with a choice of quality, and loud sound is limited rather than
  clipped. Songs in 5.1 and other surround layouts are mixed down to stereo,
  the centre and the surrounds into both sides, at a level you can choose. The
  now-playing page shows the song's quality, which opens Audio info: the path
  the sound takes from the file to the output. One button puts all of these
  options back to how they came.
- **Tracks, liked songs and playlists.** Likes and the playlists you make in
  sympHH are kept on your computer; they are not synced to a server. Whole
  albums, artists and other playlists can go into one, and one that was deleted
  can be brought back. Playlists kept on a Navidrome or other Subsonic server,
  smart playlists included, are listed as the server has them; they can be
  played but not changed.
- **Scrobbling to your server.** A Navidrome, other Subsonic or Jellyfin
  server is told which song is on and when it has been played, so its play
  counts, smart playlists and its own scrobbling to Last.fm or ListenBrainz
  follow what you play in sympHH. For a Subsonic server a song counts once
  half of it, or four minutes, has been heard; a Jellyfin server judges that
  itself from where the song stopped. A switch in Settings, under Library,
  turns it off.
- **Listening along.** See who else on your Navidrome server has a song on, and
  play the same with them: it starts where they are, and their skips, seeks,
  pauses and speed are followed. They choose the songs; your own queue comes
  back when you leave. Needs Navidrome 0.62 or later, and for them an app that
  tells the server what it plays, as sympHH does.
- **Groups on Jellyfin.** Share one queue with others on your Jellyfin server,
  and hear it at the same moment. The people button in the title bar lists the
  groups and starts one with your queue. Everyone in a group can play, pause,
  skip, seek, add, move and remove songs. Your own queue is kept, and comes
  back when you leave. Jellyfin calls this SyncPlay, so its web player can be
  in a group too. While a group watches a film, sympHH says so and leaves the
  film alone; it only plays music.
- **Smaller copies from your server.** In Settings, under Library, Streaming
  format has a Navidrome, other Subsonic or Jellyfin server send each song as
  Opus, AAC or MP3 in place of the song's own file, at a bitrate you choose
  from 64 to 320 kbps. A copy starts sooner and uses less data, which matters
  away from home. The server makes it, so the server needs ffmpeg and a
  converter for the format (Navidrome and Jellyfin come with all three), and
  its own limits come before what sympHH asks for. A song that is small already
  is fetched as it is, and so is one whose copy does not come or cannot be
  played. The now-playing page says what is playing, "FLAC → Opus · 151 kbps ·
  48 kHz", and Audio info what it was converted from. Opus runs from one song
  into the next with no gap; AAC and MP3 copies can leave a small one.
- **Now-playing page** with the queue, lyrics, or the player alone.
- **Lyrics** from files beside local tracks (`.lrc`, `.txt`), embedded tags,
  or your server. Timed lyrics follow the song, and clicking a line seeks to it.
  Chinese, Japanese and Korean lines can show a Latin-script reading, and
  Japanese kanji can carry furigana. For lyrics in other languages, a
  Translate button adds English under each line.
- **Japanese dictionary** of your choice. Furigana and romanised Japanese
  need a dictionary, which sympHH offers to download the first time it
  starts (IPADIC, 10 MB, or SudachiDict, 131 MB). You can change or remove
  it in Settings. Search uses it too, to find kanji names typed in Latin
  letters. Without one, kana are still read and kanji are left as they are.
- **Visualiser** in 24 styles, fullscreen or in the window, as strong, as
  smooth and as large as you like it, with the lyrics
  beside it or, where no cover is in its middle, over it.
- **Colour** taken from the playing album's cover, or from a palette, with
  light, dark and true-black themes.
- **Desktop integration** on Linux through MPRIS: media keys, shell widgets
  and `playerctl`.
- **Opens as you left it,** if you like: the window at its last size and place,
  and on the page you choose or the one that was open last.
- **Keyboard shortcuts** for everything common. Press Ctrl+/ in the app to
  list them.
- **Search in Settings.** Type part of a setting's name, its description or one
  of its choices, and change it right where it is found.

## Install

Download the installer for your system from the
[latest release](https://github.com/symphh-rs/sympHH-desktop/releases).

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
[Linux](https://github.com/symphh-rs/sympHH-desktop/releases/download/latest/symphh-latest-linux-x86_64.tar.gz),
[Windows](https://github.com/symphh-rs/sympHH-desktop/releases/download/latest/symphh-latest-windows-x86_64-setup.exe),
[macOS](https://github.com/symphh-rs/sympHH-desktop/releases/download/latest/symphh-latest-macos-arm64.dmg).
They may have bugs that the numbered versions don't, and update themselves only
to the next numbered version.

### Updates

An installed copy updates itself. When it starts it asks GitHub for the
newest release, downloads the new program file in the background (the title
bar shows how much of it has arrived), checks it against the release's SHA-256
list, and swaps it in the next time sympHH starts — or right away if you press
**Restart to update**. Turn this off under **Settings → Library → Update
automatically**.

A copy that can't replace its own file (one built from source, or installed
somewhere your user can't write) only tells you a newer version exists.

## Build and run

You need a recent stable Rust toolchain. On Linux you also need the usual
development packages for Wayland or X11, Vulkan, fontconfig, ALSA and D-Bus.

```bash
cargo run --release
```

The first build takes a while. The tests read Japanese with the real IPADIC
dictionary, so the first `cargo test` downloads it; the app itself is built
without one.

## Adding music

Open **Sources** and choose **Add folder** or **Add server**.

- Your password is used once to sign in and is never saved. Only a sign-in
  token is kept, in the system keychain, or in a file only you can read if no
  keychain is available.
- A song from a server plays while the rest of it is still being fetched. If
  the connection drops, it is taken up where it stopped; on a line slower than
  the music the song stops now and then to wait for more.
  The seek bar is fainter where the song is not here yet. A song you leave
  stays for up to ten minutes, so that going back to it need not start over.
- With two or more sources, one is shown at a time. Pick another by the name in
  the title bar or on the Sources page; what plays goes on, and the queue stays.
- **Multiple sources**, on the Sources page and in Settings under Library, shows
  them together. The switch beside a source then hides its songs everywhere,
  without removing it. Likes and playlists come back with it when you switch it
  on again.
- **Options** beside a Navidrome or other Subsonic server lists its libraries.
  Songs in one you switch off stay out of your tracks, albums, artists, search
  and shuffle, but the server's playlists still play them.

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

- [GitHub](https://github.com/symphh-rs/sympHH-desktop/releases) for the list
  of releases and the update itself. Nothing about you or your library is
  sent.

Only when you get a Japanese dictionary, on first start or under
**Settings → Lyrics → Japanese dictionary**, and at a later start if one you
chose is not there:

- [GitHub](https://github.com/lindera/lindera/releases), for that
  dictionary's file as the Lindera project publishes it. It is checked
  against a checksum built into sympHH. Nothing about you or your library is
  sent.

Only when you press **Settings → Equaliser → Find your headphones**:

- [GitHub](https://github.com/jaakkopasanen/AutoEq), for AutoEq's list of
  headphones, kept for two weeks, and the profile you pick. Nothing about you
  or your library is sent.

Only when you press **Translate to English** on the lyrics panel:

- [lrclib.net](https://lrclib.net) is searched by title and artist for an
  English version of the song's lyrics.
- If none lines up with the original,
  [MyMemory](https://mymemory.translated.net) machine-translates the lyric
  lines. Each song is sent once and cached; the free allowance is about
  5,000 characters a day.

## Where things are kept

On Linux, settings, sources and the saved queue are in `~/.config/symphh`,
cached covers are in `~/.cache/symphh`, and Japanese dictionaries are in
`~/.local/share/symphh/dictionaries`.

## Licence

sympHH is licensed under the GNU General Public License, version 3. See
[LICENSE](LICENSE).

The bundled Rubik and Gabarito fonts are licensed under the SIL Open Font
License; their licence texts are in [assets/fonts](assets/fonts).
