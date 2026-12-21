# Halo Tagsmith

A fast, native music and audiobook tag editor, from the same family as [Halo Music Player](https://github.com/SaraVix1/HaloMusicPlayer).

> **Status:** early. The editor works; keep a backup of files you care about. Not there yet: editing the chapters embedded inside a single `.m4b`, and the links with Halo.

## What it does

- **Work on one folder at a time.** Pick a folder at runtime and Tagsmith loads only that folder, not a whole library.
- **Live folder watching.** Changes made to the files outside the app show up automatically.
- **Full-fledged music tag editing.** Filter by any field (composer, artist, album artist, album, genre and more), select whole groups of related names, and bulk edit them.
- **Audiobook editor.** Edit audiobook metadata (title, author, narrator, series, description and cover) with the same bulk-edit workflow, and the title and number of each chapter file. A file counts as an audiobook when it is an `.m4b` or its genre is Audiobook, as in Halo.
- **Edits are written into the files.** Every change is saved in the file tags themselves, not only in a database.
- **Cover art.** Swap covers per song or per album.
- **Undo.** Every save can be undone while the folder is open.

Formats: MP3, FLAC, M4A, M4B, AAC, Ogg Vorbis, Opus, WAV and AIFF.

## Cross-platform

Windows, Linux and macOS, like Halo. Packages are planned for Windows (setup .exe and MSI), Linux (deb, AppImage, rpm) and macOS (dmg).

## Relationship with Halo

Halo has a small built-in tag editor for a single song or a whole album. Tagsmith is the separate, full-featured editor. Both read and write tags with the same code (Halo's `halo-tags` crate), so they agree on what is in a file. The two will link to each other, and Halo will offer an "Open in Halo Tagsmith" right-click option on songs.

## Tech

Pure Rust with an Iced UI, to match Halo.

- `crates/tagsmith-core`: scanning, filtering, bulk edits, undo and folder watching, without any UI. Uses `halo-tags` from the Halo repository, pinned to a commit in its `Cargo.toml`.
- `crates/tagsmith-app`: the window. `app.rs` holds the state and what each message does; `view.rs` only draws.

```bash
cargo run -p halo-tagsmith -- ~/Music/SomeFolder   # the folder is optional
cargo test --workspace                             # uses ffmpeg, if installed, to test every format
```

## Build and release pipeline

The CI and release workflow will follow Halo's setup: CI checks on every change, preview and stable releases from GitHub Actions, and a version bump workflow.

## License

Halo Tagsmith is free software under the [GNU General Public License v3.0 or later](LICENSE), like Halo.
