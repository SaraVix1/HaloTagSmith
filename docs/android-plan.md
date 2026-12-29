# Halo Tagsmith for Android — plan

Status: plan only. Nothing here is built yet.

## The idea in one line

Keep every rule of tag editing in `tagsmith-core` (Rust, no UI), and give it an
Android face written in Kotlin with Jetpack Compose. The desktop app and the
Android app then edit tags in exactly the same way, and a fix in core fixes both.

```
tagsmith-core (Rust)  ──  tagsmith-ffi (Rust, UniFFI)  ──  Kotlin bindings  ──  Compose UI
        ▲                                                                           │
        └──────────── storage callbacks (Android's files) ◄────────────────────────┘
```

## What carries over, and what doesn't

| Part | On Android |
|---|---|
| Reading and writing tags (halo-tags, lofty) | Carries over as is: pure Rust. |
| Editor, filters, names, suggestions, renaming, undo | Carries over as is. |
| Mending damaged files, clear error messages | Carries over; needs the file access below. |
| Online covers and names (ureq) | Carries over; builds for Android with rustls. Needs the INTERNET permission. |
| Settings, known names | Carry over; stored in the app's own folder. |
| Video tags (MKV, MP4) | Carries over. Saving "Directly" should be the default on phones: copying a 4 GB video needs 4 GB free. |
| Watching the folder (notify) | Replaced: Android rescans when the app comes back to the front. |
| Free-space check (fs4) | Replaced by Android's own call (StatFs), through the storage callbacks. |
| Player (rodio) | Replaced by Android's Media3 ExoPlayer, in Kotlin. |
| UI (Iced) | Replaced by Jetpack Compose. Iced has no ready Android support. |

## The one hard part: reaching the user's files

Desktop Tagsmith opens files by path. On Android 11 and later an app can't
simply open `/sdcard/Music/...` and write to it.

- **Chosen way: the folder picker** (Storage Access Framework,
  `ACTION_OPEN_DOCUMENT_TREE`). The user picks their Music folder once; Android
  remembers the grant. Every file is then reached as a `content://` address, and
  can be opened for reading and writing as a file descriptor.
- **Not chosen: "All files access"** (`MANAGE_EXTERNAL_STORAGE`). It would let
  core keep using paths, but Google Play allows it only for apps such as file
  managers and backup tools, and reviews each request. A tag editor is likely to
  be refused.

What this means for core: a small **storage layer**, a Rust trait that core uses
instead of `std::fs` for the few things it does with files:

- list a folder's files with their size and modified time;
- open a file to read, or to read and write;
- make a new file next to another (for a checked copy), then swap it in;
- rename a file;
- free space in a folder.

The desktop app gets an implementation on `std::fs` (nothing changes for it).
The Android app implements the same trait in Kotlin (ContentResolver,
DocumentsContract) and hands it to core through UniFFI's callback interfaces.
lofty can read and write any open file, so tag writing itself doesn't change.

## Steps

### 0. Tools on this machine (about half a day)

- Android Studio, with the Android SDK and the NDK.
- Rust targets: `aarch64-linux-android`, `armv7-linux-androideabi`,
  `x86_64-linux-android` (the last for the emulator).
- `cargo-ndk` to build the Rust library for each, and `uniffi-bindgen` for the
  Kotlin bindings.
- An emulator, and a phone with USB debugging for real tests.

### 1. Core ready for Android (desktop keeps working)

1. Add the storage trait; move `folder`, `edit`, `mend`, `rename`, `video` and
   `dates` onto it, with the `std::fs` implementation for desktop.
2. Put `notify`, `fs4` and anything else desktop-only behind a `desktop`
   feature, on by default.
3. Check that core builds for `aarch64-linux-android`.
4. Every existing test keeps passing, and runs against both the `std::fs` storage
   and an in-memory one (that stands in for Android's).

### 2. `tagsmith-ffi`: what Kotlin sees

A new crate that wraps core in a small, Kotlin-friendly API, made with UniFFI:

- open a folder, scan it (with progress), list files of a type;
- filters and search, selection;
- the form: fields of the selection, edit a field, save, undo;
- suggestions and known names;
- covers: from a file, online search, crop;
- audiobook renaming; video track names;
- settings.

Core stays UI-free. The FFI crate holds only translations, no rules.

### 3. The Android app (Kotlin, Jetpack Compose, Material 3)

The same flow as the desktop, laid out for a phone:

1. Start: choose Music, Audiobooks or Video; pick a folder.
2. File list, with the filter (Album, Artist, Composer, …) as chips or a
   drop-down, and search. Long-press selects; select-all.
3. Edit page for one or many files: the same fields, name suggestions while
   typing, the Suggestions card, cover with "change / find online / crop",
   Save and Undo.
4. Names page, Settings page (same options as the desktop).
5. A small player bar using Media3 ExoPlayer.
6. Halo's look: dark and light themes, Halo's blue and pink, the new icon as an
   adaptive icon (the SVG converts to an Android vector drawable).

Tablets and phones in landscape get the desktop's three panes side by side.

### 4. Testing

- Core: the existing tests, plus the damaged-file run, on the Android build
  (run on the emulator).
- App: Compose UI tests for open, edit, save, undo.
- By hand on a real phone, on copies of real music: MP3, FLAC, M4A, M4B, OGG,
  Opus, MKV, MP4; files on the SD card as well as internal storage.

### 5. Google Play

1. In Play Console: create the app (package name, for example
   `com.saravix.halotagsmith`, matching the desktop settings folder).
2. Store listing:
   - the 512 × 512 icon (we have it);
   - a 1024 × 500 feature graphic;
   - phone screenshots;
   - short and full descriptions.
3. A privacy policy page. Tagsmith keeps no account and sends nothing by itself,
   but the online lookups send names to Wikipedia, MusicBrainz and the cover
   sites. Also the Data safety form, which says the same.
4. Build a signed **App Bundle** (`.aab`); use Play App Signing with an upload
   key that we keep safe.
5. Target the API level Play currently requires for new apps.
6. Release order:
   - **Internal testing**: you and a few people, available within minutes of an
     upload.
   - **Closed testing**: personal developer accounts made after November 2023
     must run a closed test with at least 12 testers for 14 days in a row before
     they can publish to everyone. Organisation accounts don't have this rule.
   - **Production**: after the closed test, and Google's review, which usually
     takes a few days.

## Can it be on Play today?

No. There is no Android app yet: steps 0 to 3 come first. What can happen as
soon as you want:

- create the app entry and the store listing in Play Console;
- write the privacy policy;
- find 12 testers if the account is a personal one made after November 2023.

The first internal-testing build can go up as soon as the app opens a folder and
saves tags (end of step 3.3).

## Order of work, once you say go

1. Tools (step 0).
2. Storage trait in core, desktop unchanged (step 1). Released on the desktop
   first, so it is proven there.
3. FFI crate (step 2).
4. App, screen by screen (step 3), with an internal-testing build after the
   edit page works.
5. Testing (step 4), closed test, production (step 5).

## Decisions for you

- Personal or organisation developer account? That decides whether the 14-day
  closed test is needed.
- Minimum Android version. The plan assumes Android 8.0 (API 26), which covers
  nearly all phones in use.
- Free, or paid / with a one-time unlock? It changes the store setup, not the
  app.
- Should audiobooks and video be in the first release, or music first?
