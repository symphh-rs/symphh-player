# Server playlists, read-only

Date: 2026-12-26. Size: a small change (one new section on the Playlists page,
two new server calls).

## Why

The owner keeps playlists on a Navidrome server, smart ones among them
("Recently added", "Never played"). Today sympHH shows only playlists made in
sympHH, so those have to be rebuilt by hand and go stale. The aim is to play
the server's playlists from sympHH as they are on the server.

## Goals

- Every playlist a Subsonic server lists for the signed-in user appears on the
  Playlists page, in a section of its own per server.
- Opening one shows its tracks as the server has them now and plays them.
- Its tracks behave as tracks do anywhere else: play, queue, like, go to album
  or artist, add to one of the user's own playlists.
- A song the playlist has that sympHH has not seen yet is shown and playable,
  not counted as unavailable.

## Not in this change

- Editing a server playlist in any way: rename, delete, add, remove, reorder,
  or editing a smart playlist's rules.
- Jellyfin playlists.
- Keeping server playlists on disk, or showing them while the server cannot
  be reached.
- Scrobbling. Until it exists, smart playlists whose rules use play counts do
  not react to plays made in sympHH.

## Would make it a failure

- Any path that writes to the server.
- Anything that changes the shape of `collections.json`. If that file fails to
  parse, sympHH starts with no likes and no playlists and the next change
  overwrites it, so server playlists are never stored there.
- A server playlist offered as a target of "Add to…", or given "Delete
  playlist" or "Remove from this playlist".

## Constraints found in the code and on the server

- Navidrome lists smart and ordinary playlists together (`getPlaylists`), with
  no field that says "smart". `validUntil` is present only on smart playlists
  that have been evaluated (Navidrome 0.60.2 and later); `readonly` is also
  true for other users' playlists and playlists synced from files.
- Navidrome re-evaluates a smart playlist only when its owner reads its
  tracks (`getPlaylist`). Reading the list never does.
- `getPlaylist` returns full song objects with the same ids and fields as the
  `search3` call the library sync already uses. There is no paging.
- A server playlist may hold the same song more than once.
- When this was designed, track rows, right-click menus and `play` all took a
  position in the library, not a track. The library is read at launch, on
  Rescan, and when a source is added or switched on.
- The app cannot tell Navidrome from another Subsonic server.

## Approaches

1. **Live, in memory, feeding the library (chosen).** Fetch the list and each
   playlist from the server when needed and hold them in memory. Songs the
   library does not know yet are added to that server's tracks and the library
   is rebuilt, so rows and playback go on working by library position.
2. **Copy into the user's own playlists.** Rejected: a copy is stale as soon
   as a smart playlist changes, and it writes server data into the file that
   holds likes.
3. **Show only songs the library already knows.** Rejected: a "Recently
   added" smart playlist would miss exactly its newest songs until a rescan.

The owner approved approach 1 and the design below.

## Design

**Playlists page.** Under "Liked songs" and the user's own playlists, one
section per switched-on Subsonic source that has playlists or an error to
show. The heading is "On {host}", the host taken from the server address.
Rows look like the existing ones: name on the left, "N tracks" on the right,
with "Smart" before the count when the server's entry carries `validUntil`.
Smart playlists get their own icon. A fetch that fails shows one line in the
section: "Could not load playlists: {reason}".

**A server playlist's page.** The existing playlist page with these
differences: no "Delete playlist"; a "Refresh" button beside "Play"; the line
under the name reads "N tracks · on {host}", with "Smart playlist · " in
front for a smart one; rows have no "Remove from this playlist"; the empty
text is "This playlist is empty on the server."; while the first fetch runs
the body reads "Loading…"; a failed fetch keeps any tracks already shown and
puts the reason in the notice bar. A playlist the server no longer has shows
the existing "Playlist not found" state with "It is no longer on the server."

**When the server is asked.**
- The list: after each successful sync of a Subsonic source, and each time
  the Playlists page is opened.
- One playlist's tracks: each time its page is opened, and on "Refresh". What
  was shown last stays on screen until the answer arrives.

**Songs the library has not seen.** Every entry is turned into a track with
the parser the sync uses. Entries whose key is not in the library are appended
to that source's synced tracks and the library is rebuilt once. The playlist
then shows every entry, in server order, repeats included.

**Lifetime.** In memory only. Switching a source off hides its section and
drops what was fetched; removing it does the same. Other Subsonic servers get
the feature too; the "Smart" mark needs Navidrome.

**Words elsewhere.** The Playlists page subtitle and the README's lines about
playlists say that the user's own playlists are kept on this computer and
that server playlists are shown as the server has them.

## Changed while building

Decisions made after this design was approved. Where they differ from the
text above, these are what the code does.

- **Menus find what was clicked by identity.** A playlist answer that brings
  new songs rebuilds the library, which moves every position after them. A
  right-click menu or the "Add to playlist" dialog left open across that
  could act on the wrong song, and "Add to…" would save it. Track menus and
  the dialog now hold track keys; album and artist menus hold names.
- **"Loading…" only while a request is under way.** A playlist that has never
  been fetched and has no request under way reads "It could not be loaded.
  Press Refresh to try again."
- **A playlist whose songs the library does not hold says why.** While its
  server is being read: "Its songs will show once this server's library has
  been read." When the server's library has never been read: "This server's
  library could not be read. Press Rescan for it on the Sources page."
- **A playlist that answers for a server never read starts a sync of it**,
  unless one is running. A failed sync at launch would otherwise leave every
  playlist of that server blank for the session.
- **After a sync, the open server playlist is fetched again**, so songs only
  it brought in are not lost.
- **Until a playlist has been fetched, its count is the server's own**, not 0.
- **A failed fetch raises its notice only while that playlist is open.**
- **Reading a JSON reply is limited to three minutes**, so a connection that
  goes silent cannot lock a playlist until the app is restarted.
- **A list opened from the Playlists page starts at its top.** This applies to
  Liked songs and the user's own playlists as well.
- **"On {host}" leaves out a sign-in** typed into the server address.

## Left to the builder

- Names of types and functions, and where in `app.rs` they sit.
- Which Lucide icon marks a smart playlist (it must be registered in
  `assets.rs`).
- Whether a refresh in flight is shown on the "Refresh" button.
- How an answer that arrives after the user has left the page is dropped.

## Tests

- Parsing `getPlaylists` and `getPlaylist` replies, including a list with no
  playlists, a playlist with no entries, and the smart mark.
- Entries not in the library are added once and resolve afterwards; a repeat
  in the playlist stays a repeat.
- The host shown for a server address.
