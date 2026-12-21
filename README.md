# Halo Tagsmith

A fast, native music and audiobook tag editor, from the same family as [Halo Music Player](https://github.com/SaraVix1/HaloMusicPlayer).

> **Status:** planning. Nothing is built yet; this README describes the intended scope.

## What it does

- **Work on one folder at a time.** Pick a folder at runtime and Tagsmith loads only that folder, not a whole library.
- **Live folder watching.** Changes made to the files outside the app show up automatically.
- **Full-fledged music tag editing.** Filter by any field (composer, artist, album artist, album, genre and more), select whole groups of related names, and bulk edit them.
- **Audiobook editor.** Edit audiobook metadata (title, author, narrator, series, chapters and cover) with the same bulk-edit workflow.
- **Edits are written into the files.** Every change is saved in the file tags themselves, not only in a database.
- **Cover art.** Swap covers per song or per album.

## Cross-platform

Windows, Linux and macOS, like Halo. Packages are planned for Windows (setup .exe and MSI), Linux (deb, AppImage, rpm) and macOS (dmg).

## Relationship with Halo

Halo has a small built-in tag editor for a single song or a whole album. Tagsmith is the separate, full-featured editor. The two will link to each other, and Halo will offer an "Open in Halo Tagsmith" right-click option on songs.

## Tech

Pure Rust with an Iced UI, to match Halo. The tagging code may later be shared with Halo as a small library.

## Build and release pipeline

The CI and release workflow will follow Halo's setup: CI checks on every change, preview and stable releases from GitHub Actions, and a version bump workflow.

## License

Halo Tagsmith is free software under the [GNU General Public License v3.0 or later](LICENSE), like Halo.
