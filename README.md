# Halo Tagsmith

A fast, native tag editor for music, audiobooks and videos, from the same family as [Halo Music Player](https://github.com/SaraVix1/HaloMusicPlayer).

> **Status:** early. The editor works; keep a backup of files you care about. Not there yet: editing the chapters embedded inside a single `.m4b`, and the links with Halo.

## What it does

- **Music, Audiobooks or Video.** Choose one at the start; each has its own list of folders opened before.
- **Work on one folder at a time.** Tagsmith loads only the folder you pick, not a whole library.
- **Live folder watching.** Changes made to the files outside the app show up automatically.
- **Full-fledged music tag editing.** Filter by any field (composer, artist, album artist, album, genre and more), select whole groups of related names, and bulk edit them.
- **Audiobook editor.** Edit audiobook metadata (title, author, narrator, series, description and cover) with the same bulk-edit workflow, and the title and number of each chapter file. A file counts as an audiobook when it is an `.m4b` or its genre is Audiobook, as in Halo. A folder opened as Audiobooks shows all its audio there when no file is marked like that.
- **Rename the files of a book.** One pattern (`Ponniyin Selvan ###`) names all files by the number found in their old names. The chapter title and number in the tags are set to match.
- **Video editor.** Title, show, season, episode, date, director, cast, description, cover and more, and the names of the video, audio and subtitle tracks. Clean titles are suggested from the names of files and folders, to confirm: show, season and episode of a whole series (S01E02, 1x02, or "01" in Some Show/Season 1), title and year of a film, and the same title in the names of audio and subtitles. The poster search shows the IMDb ID, and can keep it in the comments; with an option in Settings (off at first) also in a film's file name, where Jellyfin reads it. Picture and sound are never touched. Save through a checked copy, or directly in the file (fast, no extra space; if it is cut off, the old tags are put back at the next start).
- **Edits are written into the files.** Every change is saved in the file tags themselves, not only in a database.
- **Listen while editing.** Play the selected song or chapter in the editor, with a position bar, to hear which one it is. Not for Opus files and videos.
- **File names.** The editor shows the file's name; change it there, or take it from the title. Subtitle files beside a video are renamed with it.
- **Right-click menu.** Show and select every file that shares an album, artist, composer or any other tag with the one you clicked.
- **Suggestions.** Tags with odd characters, album artists that differ within one album, track names with a site in them or without the video's title, and known names while you type, each field with its own.
- **Names page.** Remembers the names of every folder you open (at most 5000 per field, in one small file). Only when you press its button are new names sent to Wikipedia, and for music to MusicBrainz, to find other spellings; you pick which one is right.
- **Cover art.** Swap covers per song or per album, from a file, a link, or an online search. New covers become JPEGs of at most 750 × 750 pixels and under 500 KB, as in Halo Music Player. Crop the old or new one at any time (1:1, vertical, horizontal or free). The search lists the films, albums or books of that name with their year and language; pictures load only for the one you pick. It asks free sources one after the other until one knows the name: Apple and MusicBrainz for music, Apple and Open Library for audiobooks, Wikipedia, TVmaze and Apple for video. A film or series that isn't found by name can be found by its IMDb ID (Wikidata and TVmaze know it). With your own free key, video also uses TMDB, which has larger posters and horizontal pictures of films. Only the name, artist or year you search for is sent, and only when you open the search. This product uses the TMDB API but is not endorsed or certified by TMDB.
- **Undo.** Every save can be undone while the folder is open.
- **Updates.** When Tagsmith starts, at most once a day while nothing is new, it asks GitHub for the list of its releases, and offers a newer one; nothing about you or your files is sent. Stable versions only, unless you turn on previews in Settings; there you can also turn the check off. A download is used only if its size and checksum are those of the release. An AppImage keeps its file name when it is replaced.

Formats: MP3, FLAC, M4A, M4B, AAC, Ogg Vorbis, Opus, WAV and AIFF; MKV, WebM, MP4, M4V and MOV. Not supported: covers in WebM, and longer tags in fragmented (streaming) MP4s without room for them.

## Cross-platform

Windows, Linux and macOS, like Halo. Packages are planned for Windows (setup .exe and MSI), Linux (deb, AppImage, rpm) and macOS (dmg).

## Relationship with Halo

Halo has a small built-in tag editor for a single song or a whole album. Tagsmith is the separate, full-featured editor. Both read and write tags with the same code (Halo's `halo-tags` crate), so they agree on what is in a file. The two will link to each other, and Halo will offer an "Open in Halo Tagsmith" right-click option on songs.

## Tech

Pure Rust with an Iced UI, to match Halo.

- `crates/tagsmith-core`: everything except the screen, so that another app (Android, say) can be built on it. `editor.rs` is the open folder as the user works on it: filters, selection, typed edits, what Save writes, undo. Around it: scanning, writing tags, renaming, folder watching, video tags (`video/`), covers online, suggestions, the names memory and settings. It must not depend on a UI library. Uses `halo-tags` from the Halo repository, pinned to a commit in its `Cargo.toml`.
- `crates/tagsmith-app`: the desktop app. `app.rs` passes what the user does to the editor and runs the slow work in the background; `view.rs` only draws; `player.rs` plays sound; `settings.rs` says where files live.

```bash
cargo run -p halo-tagsmith -- ~/Music/SomeFolder   # the folder is optional
cargo test --workspace                             # uses ffmpeg, if installed, to test every format
```

## Build and release pipeline

The CI and release workflow follow Halo's setup: CI checks on every pull request, preview and stable releases from GitHub Actions, and a version bump workflow. A release has the packages for Windows, Linux and macOS and two Android APKs: ARMv8 for 64-bit phones, which is nearly all of them, and ARMv7 for old 32-bit ones. Each system's packages are listed in the release as soon as they are ready; the first ones make it public.

Changes only ever go from `dev` to `main`, never back:

- `dev` carries the next version and takes pull requests. **Actions → Release → Run workflow** on `dev` publishes a preview of it.
- **Actions → Release stable → Run workflow** on `dev` publishes the stable release: it checks the release notes, runs CI, and moves `main` up to `dev`'s commit. `main` takes no pull requests, so an urgent fix goes through `dev` too.
- Once the stable release has succeeded, `dev` alone moves to the next version.

Every build is given its release's tag (`TAGSMITH_TAG`), which the app shows and compares with newer releases. Without it, it is a build of one's own, which looks for updates only when asked. To try updating against a server of your own, build with `TAGSMITH_RELEASES` set to the address of a list like GitHub's.

Android installs an update only over an app signed with the same key. The key is made once, by hand, and kept safe with a copy elsewhere; without it nobody can update the app any more:

```bash
keytool -genkeypair -v -storetype PKCS12 -keystore halo-tagsmith.jks -alias tagsmith -keyalg RSA -keysize 4096 -validity 10000
```

```bash
base64 -w0 halo-tagsmith.jks > halo-tagsmith.txt
```

Two repository secrets (Settings → Secrets and variables → Actions) let the release workflow sign with it: `ANDROID_KEYSTORE_BASE64`, the text in that file, and `ANDROID_KEYSTORE_PASSWORD`. Without them a release has no APK, and the desktop packages come out alone. Never commit the key.

Google Play doesn't allow apps to update themselves. For a build meant for it, `-Pstore=play` leaves that out, with its permission.

## License

Halo Tagsmith is free software under the [GNU General Public License v3.0 or later](LICENSE), like Halo.
