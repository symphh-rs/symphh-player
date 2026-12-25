# Server Playlists Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show the playlists a Subsonic server keeps (Navidrome's smart playlists among them) on the Playlists page and play them, without being able to change them.

**Architecture:** Two new read-only calls on the Subsonic client return a list of playlists and one playlist's songs as ordinary `Track`s. The shell holds them in memory per source, asks again whenever the Playlists page or a playlist is opened, and adds songs the library has not seen to that source's synced tracks so that rows, menus and playback keep working by library position.

**Tech Stack:** Rust 2024, GPUI through `gpui-kit` 1.1.0, `ureq` 3 (blocking, called from the background executor), `serde`, `anyhow`.

**Spec:** `docs/superpowers/specs/2026-12-26-server-playlists-design.md`

## Global Constraints

- Nothing in this change writes to a server. Only `getPlaylists` and `getPlaylist` are added.
- `collections.json` and the types saved in it (`Collections`, `Playlist`, `LyricsPick`) do not change.
- A server playlist is never a target of "Add to…", and never gets "Delete playlist" or "Remove from this playlist".
- Server playlists live in memory only. No new file is written.
- Exact words on screen: "On {host}", "As the server has them. They can't be changed here.", "Smart", "Could not load playlists: {reason}", "Refresh", "Smart playlist · ", "N tracks · on {host}", "This playlist is empty on the server.", "Loading…", "Could not load the playlist: {reason}", "Playlist not found" with "It is no longer on the server.".
- Spelling in comments and text is British, as in the rest of the code. Comments say why, in plain words, one or two lines.
- Work only in the worktree this plan is run from, on its branch `worktree-server-playlists`. One commit per task, made with the command in the task's last step; never push, never touch another branch.
- A commit message is one plain sentence in the style of `git log` (for example "Make the buttons in the title bar work on Windows"), followed by a blank line and `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.
- Do not run the app. Check with `cargo test` and `cargo build`.

## Review Focus

1. A reply that leaves fields out (a playlist with only an `id`, no `entry` at all, a song with no title): it must parse, with "Untitled playlist" and no songs. Test in Task 1.
2. The same song twice in a playlist: both rows show, in the server's order, and the song is added to the library once. Tests in Task 1 and Task 2.
3. A source switched off or removed while a request is under way: the answer is dropped, no section comes back, nothing is added to that source's tracks. No test is possible without a window; the Task 2 reviewer reads for it.
4. A server that cannot be reached when the Playlists page opens: the user's own playlists stay as they were and the section shows one error line. Reviewer reads for it in Task 3.
5. A smart playlist with no limit (the whole library): rows are a virtual list and the library is rebuilt once per answer, not once per song. Reviewer reads for it in Tasks 2 and 3.

---

### Task 1: Ask a Subsonic server for its playlists

**Files:**
- Modify: `src/sources/subsonic.rs`
- Modify: `src/sources/mod.rs`
- Modify: `src/config.rs`
- Test: the `tests` modules of `src/sources/subsonic.rs` and `src/config.rs`

**Interfaces:**
- Consumes: `Song::into_track(self, source_id: &str) -> Track`, `parse_response(text: &str) -> Result<Response>`, `Client::get_json` (all in `src/sources/subsonic.rs`).
- Produces:
  - `pub struct PlaylistInfo { pub id: String, pub name: String, pub songs: usize, pub smart: bool }` in `src/sources/subsonic.rs`, deriving `Clone, Debug, PartialEq`. `songs` is the server's `songCount`; `smart` is true when the entry has `validUntil`; an empty or missing name becomes "Untitled playlist".
  - `pub struct Missing;` in `src/sources/subsonic.rs`: the error for Subsonic error code 70, with `Display` "The server no longer has this." and `std::error::Error`.
  - `Client::playlists(&self) -> Result<Vec<PlaylistInfo>>` (endpoint `getPlaylists`, no parameters).
  - `Client::playlist(&self, id: &str, source_id: &str) -> Result<Option<(PlaylistInfo, Vec<Track>)>>` (endpoint `getPlaylist`, parameter `id`). `None` when the server answers with error 70. Songs keep the server's order, repeats included.
  - `pub fn playlists(source: &SourceConfig) -> Result<Vec<subsonic::PlaylistInfo>>` and `pub fn playlist(source: &SourceConfig, id: &str) -> Result<Option<(subsonic::PlaylistInfo, Vec<Track>)>>` in `src/sources/mod.rs`. Folder and Jellyfin sources give `Ok(Vec::new())` and `Ok(None)`.
  - `SourceConfig::host(&self) -> Option<String>` in `src/config.rs`: the server address without its scheme and without any path, port kept; `None` for a folder.

- [ ] **Step 1: Write the failing tests in `src/sources/subsonic.rs`**

```rust
#[test]
fn parses_the_list_of_playlists() {
    let json = r#"{"subsonic-response":{"status":"ok","playlists":{"playlist":[
        {"id":"p1","name":"Recently added","songCount":50,"duration":12000,"readonly":true,
         "validUntil":"2026-12-26T10:00:05Z"},
        {"id":"p2","name":"Road trip","songCount":41,"owner":"someone","public":true,"readonly":false},
        {"id":"p3"}
    ]}}}"#;
    let info = |id: &str, name: &str, songs, smart| PlaylistInfo { id: id.into(), name: name.into(), songs, smart };
    assert_eq!(
        playlists_from(parse_response(json).unwrap()),
        vec![
            info("p1", "Recently added", 50, true),
            info("p2", "Road trip", 41, false),
            info("p3", "Untitled playlist", 0, false),
        ]
    );
    let none = r#"{"subsonic-response":{"status":"ok","playlists":{}}}"#;
    assert!(playlists_from(parse_response(none).unwrap()).is_empty());
    let absent = r#"{"subsonic-response":{"status":"ok"}}"#;
    assert!(playlists_from(parse_response(absent).unwrap()).is_empty());
}

#[test]
fn a_playlist_keeps_the_servers_order_and_its_repeats() {
    let json = r#"{"subsonic-response":{"status":"ok","playlist":{"id":"p1","name":"Mix","songCount":3,
        "validUntil":"2026-12-26T10:00:05Z","entry":[
        {"id":"42","title":"One","artist":"Art","album":"Alb","duration":200},
        {"id":"43"},
        {"id":"42","title":"One","artist":"Art","album":"Alb","duration":200}
    ]}}}"#;
    let (info, tracks) = playlist_from(parse_response(json).unwrap(), "src").unwrap();
    assert_eq!(info, PlaylistInfo { id: "p1".into(), name: "Mix".into(), songs: 3, smart: true });
    let ids: Vec<_> = tracks.iter().map(|t| t.locator.clone()).collect();
    assert_eq!(ids, ["42", "43", "42"].map(|id| Locator::Subsonic(id.into())));
    assert_eq!(tracks[1].title, "Untitled");
    assert!(tracks.iter().all(|t| t.source_id == "src"));
}

#[test]
fn an_empty_playlist_and_one_the_server_lost() {
    let empty = r#"{"subsonic-response":{"status":"ok","playlist":{"id":"p9","name":"Empty","songCount":0}}}"#;
    let (info, tracks) = playlist_from(parse_response(empty).unwrap(), "src").unwrap();
    assert_eq!((info.name.as_str(), info.smart, tracks.len()), ("Empty", false, 0));
    let gone = r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"playlist not found"}}}"#;
    assert!(parse_response(gone).err().unwrap().is::<Missing>());
}

#[test]
fn asks_a_server_for_its_playlists() {
    // A stand-in server on this machine: it answers each request with the
    // next reply and records what was asked.
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let replies = [
        r#"{"subsonic-response":{"status":"ok","playlists":{"playlist":[{"id":"p 1","name":"Mix","songCount":1}]}}}"#,
        r#"{"subsonic-response":{"status":"ok","playlist":{"id":"p 1","name":"Mix","songCount":1,"entry":[{"id":"42"}]}}}"#,
        r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"not found"}}}"#,
    ];
    let server = std::thread::spawn(move || {
        let mut asked = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap();
            asked.push(String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or("").to_string());
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
        asked
    });
    let client = Client::new(&base, "me", Credentials { salt: "s".into(), token: "t".into() });
    assert_eq!(client.playlists().unwrap().len(), 1);
    let (_, tracks) = client.playlist("p 1", "src").unwrap().unwrap();
    assert_eq!(tracks.len(), 1);
    assert!(client.playlist("gone", "src").unwrap().is_none());
    let asked = server.join().unwrap();
    assert!(asked[0].starts_with("GET /rest/getPlaylists.view?"), "{}", asked[0]);
    assert!(asked[1].starts_with("GET /rest/getPlaylist.view?") && asked[1].contains("&id=p%201"), "{}", asked[1]);
    assert!(asked.iter().all(|line| line.starts_with("GET ")));
}
```

- [ ] **Step 2: Write the failing test in `src/config.rs`**

```rust
#[test]
fn a_servers_host_is_its_address_without_scheme_or_path() {
    let server = |url: &str| SourceConfig {
        id: "s".into(),
        kind: SourceKind::Subsonic { url: url.into(), username: "me".into() },
        enabled: true,
    };
    assert_eq!(server("https://music.example.org").host().as_deref(), Some("music.example.org"));
    assert_eq!(server("http://192.168.1.5:4533/navidrome").host().as_deref(), Some("192.168.1.5:4533"));
    let folder = SourceConfig { id: "f".into(), kind: SourceKind::Local { path: "/music".into() }, enabled: true };
    assert_eq!(folder.host(), None);
}
```

- [ ] **Step 3: Run them and see them fail**

Run: `cargo test --bin symphh playlist 2>&1 | tail -20` and `cargo test --bin symphh a_servers_host 2>&1 | tail -20`
Expected: compile errors naming `PlaylistInfo`, `playlists_from`, `playlist_from`, `Missing`, `host`.

- [ ] **Step 4: Implement in `src/sources/subsonic.rs`**

Add `PlaylistInfo`, `Missing`, two optional fields on `Response` (`playlists`, `playlist`) with the structs they need, the private `playlists_from(response: Response) -> Vec<PlaylistInfo>` and `playlist_from(response: Response, source_id: &str) -> Option<(PlaylistInfo, Vec<Track>)>`, and the two `Client` methods. In `parse_response`, error code 70 becomes `anyhow::Error::new(Missing)`; `Client::playlist` turns exactly that error into `Ok(None)`.

- [ ] **Step 5: Implement `sources::playlists`, `sources::playlist` in `src/sources/mod.rs` and `SourceConfig::host` in `src/config.rs`**

Both `sources` functions build the client with `subsonic::Client::for_source`, as `sync` does.

- [ ] **Step 6: Run the tests**

Run: `cargo test --bin symphh 2>&1 | tail -15`
Expected: every test passes, the five new ones among them.

- [ ] **Step 7: Commit**

```bash
git add -- src/sources/subsonic.rs src/sources/mod.rs src/config.rs
git commit -m "Ask a Subsonic server for its playlists" -m "Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>"
```

---

### Task 2: Hold server playlists in the shell and fetch them

**Files:**
- Modify: `src/app.rs`
- Test: the `tests` module at the end of `src/app.rs` (it imports names one by one, not `super::*`)

**Interfaces:**
- Consumes: from Task 1, `sources::playlists`, `sources::playlist`, `subsonic::PlaylistInfo`. From `src/app.rs`: `Shell::sync`, `Shell::rebuild`, `Shell::fetch_covers(&mut self, source: SourceConfig, cx)`, `Shell::is_enabled`, `Shell::source`, `Shell::go`, `Shell::enable_source`, `Shell::remove_source`, `Shell::go_back`, the fields `synced`, `library`, `notice`.
- Produces:
  - `View::ServerPlaylist { source: String, id: String }`. `View::tab` maps it to `Tab::Playlists`; `go_back` sends it to `View::Playlists`.
  - `struct ServerPlaylists { lists: Vec<PlaylistInfo>, error: Option<String>, songs: HashMap<String, Vec<TrackKey>> }` deriving `Default`. `songs` is keyed by playlist id and holds what was last fetched, in the server's order.
  - Shell fields `server_playlists: HashMap<String, ServerPlaylists>` (by source id) and `fetching: HashSet<String>` (a source id while its list is being fetched; `"{source id}\n{playlist id}"` while one playlist is).
  - `fn fetch_playlists(&mut self, source: SourceConfig, cx: &mut Context<Self>)`
  - `fn fetch_playlist(&mut self, source_id: &str, playlist: &str, cx: &mut Context<Self>)`
  - `fn server_playlist_tracks(&self, source: &str, id: &str) -> Option<Vec<usize>>`: library positions of the fetched songs that the library holds, in order; `None` until the playlist has been fetched.
  - `fn unknown_tracks(known: &HashMap<TrackKey, usize>, entries: &[Track]) -> Vec<Track>` (free function): the entries the library does not hold, each once, in first-seen order.

- [ ] **Step 1: Write the failing test in `src/app.rs`**

Add `unknown_tracks` and what the test needs to the `use super::{…}` line of the tests module.

```rust
#[test]
fn songs_new_to_the_library_are_added_once() {
    let song = |id: &str| Track {
        source_id: "src".into(),
        locator: Locator::Subsonic(id.into()),
        title: id.into(),
        artist: "a".into(),
        album: "b".into(),
        album_artist: "a".into(),
        disc: 1,
        number: 0,
        secs: 0,
        added: 0,
        cover: None,
        cover_id: None,
        bitrate: None,
        format: None,
        bit_depth: None,
        sample_rate: None,
        gain_track: None,
        gain_album: None,
    };
    let known: HashMap<TrackKey, usize> = [(song("1").key(), 0)].into();
    let entries = [song("1"), song("2"), song("2"), song("3")];
    let new: Vec<String> = unknown_tracks(&known, &entries).into_iter().map(|t| t.title).collect();
    assert_eq!(new, ["2", "3"]);
    assert!(unknown_tracks(&known, &[song("1")]).is_empty());
}
```

- [ ] **Step 2: Run it and see it fail**

Run: `cargo test --bin symphh songs_new_to_the_library 2>&1 | tail -20`
Expected: a compile error naming `unknown_tracks`.

- [ ] **Step 3: Add the view, the state and `unknown_tracks`**

Add the `View` variant and its two mappings, `ServerPlaylists`, the two Shell fields (initialised empty in `Shell::new`), and `unknown_tracks`. Every exhaustive `match` on `View` needs an arm to compile; in `page`, send `View::ServerPlaylist { .. }` to `self.playlists_page(p, cx)` as a stand-in that Task 3 replaces.

- [ ] **Step 4: Implement `fetch_playlists`**

It returns at once unless the source is a switched-on Subsonic source and its id is not already in `fetching`. It follows the pattern of `Shell::sync`: `cx.background_executor().spawn` for `sources::playlists`, then `cx.spawn` and `this.update`. On the answer: take the id out of `fetching`; if the source is gone or switched off, drop the answer; on success replace `lists`, clear `error`, and forget `songs` of playlists no longer listed; on failure set `error` to `format!("{err:#}")` and keep `lists`.

- [ ] **Step 5: Implement `fetch_playlist` and `server_playlist_tracks`**

Same pattern with `sources::playlist`, keyed in `fetching` by `"{source id}\n{playlist id}"`. On the answer, after the same gone-or-off check:
- `Ok(Some((info, tracks)))`: if `synced` already has this source and `unknown_tracks(&this.library.by_key, &tracks)` is not empty, append them to that source's `synced` tracks, call `rebuild(cx)` once and `fetch_covers(source, cx)`. Never create a `synced` entry here: `enable_source` reads its presence as "already synced". Store the keys of all entries under the playlist id and replace the playlist's `PlaylistInfo` in `lists` (push it if absent).
- `Ok(None)`: remove the playlist from `lists` and `songs`.
- `Err(err)`: `notice = Some(format!("Could not load the playlist: {err:#}"))`; keep what was fetched before.

- [ ] **Step 6: Call them**

- `sync`, success branch: `fetch_playlists(source.clone(), cx)` next to `fetch_covers`.
- `go`: after the view is set, `View::Playlists` fetches the list of every switched-on Subsonic source; `View::ServerPlaylist { source, id }` fetches that playlist.
- `enable_source`: switching off removes the source's `server_playlists` entry; switching on a source that was already synced fetches its list.
- `remove_source`: remove its `server_playlists` entry.

- [ ] **Step 7: Run the tests and build**

Run: `cargo test --bin symphh 2>&1 | tail -15` then `cargo build 2>&1 | tail -15`
Expected: every test passes; the build finishes. Warnings that `server_playlist_tracks` and the `ServerPlaylist` view are not used yet are expected and go away in Task 3; no other new warning.

- [ ] **Step 8: Commit**

```bash
git add -- src/app.rs
git commit -m "Fetch a server's playlists and keep them in memory" -m "Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>"
```

---

### Task 3: Show them on the Playlists pages

**Files:**
- Modify: `src/app.rs`
- Modify: `src/assets.rs`
- Modify: `README.md`
- Test: the `tests` module at the end of `src/app.rs`

**Interfaces:**
- Consumes: from Task 2, `View::ServerPlaylist`, `ServerPlaylists`, `Shell::server_playlists`, `Shell::fetching`, `fetch_playlist`, `server_playlist_tracks`. From Task 1, `SourceConfig::host`, `PlaylistInfo`. From `src/app.rs`: `playlists_page`, `track_list_page`, `track_row`, `track_menu_in`, `page`, `back_button`, `headline_text`, `list_page`, `scrolling_list`, `chip`, `empty_state`, `plural`, `play`.
- Produces:
  - `fn playlist_rows(&self, tracks: Vec<usize>, inside: Option<String>, cx: &mut Context<Self>) -> UniformList`: the virtual list now built inline in `track_list_page` (rows that play the list from the clicked row, with the track menu). `track_list_page` uses it; `inside` is the user's own playlist the rows belong to.
  - `fn server_playlist_page(&self, source: &str, id: &str, p: Palette, cx: &mut Context<Self>) -> AnyElement`
  - `fn server_playlist_detail(smart: bool, shown: usize, hidden: usize, host: &str) -> String` (free function): the line under a server playlist's name.

- [ ] **Step 1: Write the failing test in `src/app.rs`**

```rust
#[test]
fn a_server_playlist_says_what_it_is_and_where() {
    assert_eq!(server_playlist_detail(false, 41, 0, "music.example.org"), "41 tracks · on music.example.org");
    assert_eq!(server_playlist_detail(true, 1, 0, "h"), "Smart playlist · 1 track · on h");
    assert_eq!(
        server_playlist_detail(true, 48, 2, "h"),
        "Smart playlist · 48 tracks · 2 not available right now · on h"
    );
}
```

- [ ] **Step 2: Run it and see it fail**

Run: `cargo test --bin symphh a_server_playlist_says 2>&1 | tail -20`
Expected: a compile error naming `server_playlist_detail`.

- [ ] **Step 3: Register two icons in `src/assets.rs`**

One for a smart playlist and one for "Refresh". First choice `Sparkles` and `RefreshCw`; check that each is a variant of the `Lucide` enum that `gpui-kit` 1.1.0 re-exports (look in `~/.cargo/registry/src/*/gpui-kit-1.1.0` and the crates it re-exports), and fall back to `WandSparkles` and `RotateCw` if not.

- [ ] **Step 4: Add the sections to `playlists_page`**

- The subtitle becomes "Your playlists are kept on this computer. Right-click a track or album to add it to one."
- The `entry` closure takes one more argument, `mark: Option<&'static str>`, drawn with `chip` before the count. The existing callers pass `None`.
- After the user's own rows, for each switched-on source in `self.sources` order whose `server_playlists` entry has lists or an error: a block with the heading "On {host}" (display font, `text_lg`, medium), the line "As the server has them. They can't be changed here." (`text_sm`, `on_surface_variant`), the error as "Could not load playlists: {reason}" in `p.error` when there is one, and one row per playlist: the smart icon and the mark "Smart" when `smart`, `Lucide::ListMusic` and no mark otherwise; the count is `PlaylistInfo::songs`; a click goes to `View::ServerPlaylist`. Element ids are unique across sections.

- [ ] **Step 5: Extract `playlist_rows` and write `server_playlist_page`**

`server_playlist_page` has the layout of `track_list_page` with these differences:
- No delete button. A ghost "Refresh" button with the refresh icon sits before "Play"; it calls `fetch_playlist` and is disabled while that playlist's key is in `fetching`.
- The line under the name is `server_playlist_detail(smart, shown, hidden, host)`, where `shown` is the number of rows and `hidden` is fetched songs the library does not hold.
- Rows come from `playlist_rows(tracks, None, cx)`, so there is no "Remove from this playlist" and the user's own playlists are all offered by "Add to…".
- Body when there are no rows: "Loading…" until the playlist has been fetched, then "This playlist is empty on the server."
- A playlist that is neither in `lists` nor being fetched: `empty_state(Lucide::ListMusic, "Playlist not found", "It is no longer on the server.", p)`.

`page` sends `View::ServerPlaylist { source, id }` to it.

- [ ] **Step 6: Update `README.md`**

In "What it does", the bullet "Tracks, liked songs and playlists." gains: "Playlists kept on a Navidrome or other Subsonic server, smart playlists included, are listed as the server has them; they can be played but not changed." Change nothing else in the file.

- [ ] **Step 7: Run everything**

Run: `cargo test --bin symphh 2>&1 | tail -15` then `cargo build 2>&1 | tail -15`
Expected: every test passes; the build finishes with no warning that was not there before this plan.

- [ ] **Step 8: Commit**

```bash
git add -- src/app.rs src/assets.rs README.md
git commit -m "Show a server's playlists on the Playlists page" -m "Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>"
```
