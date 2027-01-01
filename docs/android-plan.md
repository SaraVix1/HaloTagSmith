# Halo Tagsmith for Android — plan

Status: core and the bridge build for Android, and the first screens (`android/`)
run on an emulated Android 12 phone and Android 37 tablet: pick a folder, filter,
search, select, edit, save, undo. What is missing is listed under step 3. Not
tried on a real phone yet. Drawings of the main
screens: https://claude.ai/artifact/R9cLm2uTKGCMggbCiibu71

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

## Every desktop feature, on Android

The rule: the Android app has everything the desktop app has. The first public
release waits until every line here works; earlier test builds may lack some.
A feature added to the desktop later gets a line here too.

**Opening and finding files**
- [ ] Music, Audiobooks and Video, each with its own list of folders opened before; take one off the list
- [ ] Switch type while a folder is open
- [ ] Changes made outside the app show up (while open where Android reports them, on return to the app, and a refresh button)
- [ ] Filter by any field, several filters together, search within the names
- [ ] Tick names, **Similar** for other spellings, rename all ticked at once
- [ ] Search files, sort by any field, select all
- [ ] The right-click menu, on long-press: play, or select every file sharing an album, artist or any other tag; add to what is shown
- [ ] Column widths: on wide screens, with reset; a phone's list has no columns

**Editing**
- [ ] Every field for one or many files; clear or put back a single field; the extra fields under "More"; description
- [ ] Title and number of each song or chapter in one list; number them in order
- [ ] Known names while typing, also for the second and later names
- [ ] Suggestions: take one, take all, or keep as it is
- [ ] File name: change it, take it from the title, or the title from it; subtitle files follow
- [ ] Rename a book's files by a pattern, with numbers changed or files skipped by hand
- [ ] Video: picture, audio and subtitle track names, following a changed title or not; save directly or through a checked copy
- [ ] Save, discard, undo; ask about unsaved changes before leaving
- [ ] Repair damaged files; the same clear error messages, and the list of files that failed
- [ ] After a video save is cut off, the old tags are put back at the next start

**Covers**
- [ ] From a file, a picture's or page's link (a copied link is filled in), or online
- [ ] Online: title, artist, year, language, IMDb ID, more sources, vertical and horizontal pictures, own TMDB key
- [ ] For the selected songs or the whole album; remove; put back
- [ ] Large view; crop old or new (1:1, vertical, horizontal, free)
- [ ] Halo's size rules (JPEG, 750 x 750, under 500 KB)

**Names page**
- [ ] Known names by type and field, search, forget one
- [ ] Look up spellings online, stop, pick one or keep your own, write them into the folder's files

**Player**
- [ ] Play and pause, position bar, volume kept for the next start
- [ ] Every format the desktop plays, AIFF and Apple Lossless (ALAC) included

**Easy to use**
- [ ] The rules under "Easy to use" (step 3) hold on every screen

**Phones and tablets**
- [ ] Every line of this list works in the narrow, medium and wide layouts
- [ ] Turning the device or resizing the window keeps the selection and unsaved edits

**Settings and the rest**
- [ ] Every option of the desktop's Settings page, and Reset to defaults
- [ ] Light and dark
- [ ] Keyboard shortcuts, when a keyboard is attached (Ctrl shortcuts, Space, Escape)
- [ ] Dropping a folder (opens it) or a picture (sets the cover) on the window: the pickers do the same, and dropping where Android supports it

Three need extra care:

- **AIFF and ALAC**: ExoPlayer may not play these by itself. Check early; if not,
  add a decoder, or play them through the Rust decoder the desktop uses.
- **Undo**: Android can close an app in the background at any time. What undo
  needs must be kept on disk, so it is still there on return.
- **Changes from outside**: Android doesn't report every change in a picked
  folder, so the rescan on return and the refresh button are needed as well.

## Steps

### 0. Tools on this machine (about half a day)

- A full JDK 21 (`openjdk-21-jdk-headless`; the runtime alone lacks `javac`).
- The Android SDK (command-line tools) and the NDK; Android Studio is optional.
- Rust targets: `aarch64-linux-android`, `armv7-linux-androideabi`,
  `x86_64-linux-android` (the last for the emulator).
- `cargo-ndk` to build the Rust library for each, and `uniffi-bindgen` for the
  Kotlin bindings.
- An emulator, and a phone with USB debugging for real tests.

### 1. Core ready for Android (desktop keeps working)

1. Add the storage trait; move `folder`, `edit`, `mend`, `rename`, `video` and
   `dates` (since moved to the tag library) onto it, with the `std::fs` implementation for desktop.
2. Put `notify`, `fs4` and anything else desktop-only behind a `desktop`
   feature, on by default.
3. Check that core builds for `aarch64-linux-android`.
4. Every existing test keeps passing, and runs against both the `std::fs` storage
   and an in-memory one (that stands in for Android's).

Done in `storage.rs`: the app mounts its storage under a made-up folder, and
core takes paths below it like any other. A swap that Android cuts off is
finished at the next start.

Still open:

- Songs are copied to a private file to be read, since `halo-tags` only takes
  paths. That is right but slow for a large folder (100 songs of 8 MB take 5
  seconds in the emulator; the small covers are read the same way): `halo-tags` (in Halo's
  repository) needs functions that take an open file.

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

Done in `crates/tagsmith-ffi`: `Session` is the one object the screens use, and
`FolderAccess` is what Kotlin writes to reach a picked folder.
`scripts/kotlin-bindings.sh <folder>` makes the Kotlin side from the code. Its
tests open, edit, save and undo through file descriptors, as Android will.
Android closes apps in the background, so undo is kept on disk for the folder
last open.

Still open:

- Unsaved typing is lost if Android closes the app: the screens have to keep it.

### 3. The Android app (Kotlin, Jetpack Compose, Material 3)

The same flow as the desktop, laid out for a phone. The outline is below; the
checklist above says what must be in it:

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

One app for phones and tablets, with every feature on both. The layout follows
the width of the window, not the kind of device:

- **Narrow** (a phone upright): one page at a time: names, files, edit.
- **Medium** (a small tablet upright, many phones on their side): files and the
  edit form side by side; names in a panel that slides in.
- **Wide** (a tablet on its side): the desktop's three panes, with columns that
  can be resized.

Turning the device, split screen and folding phones switch between these without
losing the selection or what was typed.

Built so far (`android/`; `./gradlew assembleDebug`, or with `-Pabis=x86_64` for
the emulator only): the start, folder, files and edit pages, the names panel, in
one, two or three panes. Gradle builds core and makes the Kotlin bindings.

Videos go by their file names: first in the list, with the title below, and at
the top of the edit page (the user's wish). The list shows season and episode,
and one button suggests, to be confirmed, what the names of the selected files and
their folders say (`episode.rs`): title, show, season and episode of a series; title
(never with the year) and Year tag of a film; the title in the track names.
A picked folder's real name reaches core through `call_folder`. The desktop app has
the same. Separators of names: the word "and" (off at first) and the user's own can
be added in Settings, and each can also be written between names (";" at first). The poster search shows IMDb IDs and keeps one
in the comments tag (the user's choice). Settings can add it to a film's file name too
(`[imdbid-tt…]`, off at first): Jellyfin reads it only there and in folder names.

Covers online (`CoverPage.kt`): search, choose which one, then its pictures; the
link of a picture works as the name, or with its own button; the user's own TMDB key for video.

Also there: cropping and the large cover (`CropPage.kt`), listening with Android's
own player (`Player.kt`; it stops when the app isn't seen), renaming a book's
files (`RenamePage.kt`), the Names page (`KnownPage.kt`), Settings
(`SettingsPage.kt`; the theme can follow the phone). With room for it the list is
the desktop's table (`columns.rs` in core), with columns to drag and sort by. A
picture can be dropped on the cover. Keys: Ctrl+S, Ctrl+O, Ctrl+A, Ctrl+P (play).

Different on purpose: the phone's own volume keys instead of a volume slider, and
only whole folders picked through Android, not dropped ones.

**Every feature goes into both apps, desktop and Android** (the user's rule).
Compared one by one on 2026-12-29.

Still to build: keeping unsaved typing when Android closes the app.

#### Easy to use

The Android app is made for touch, not a copy of the desktop's screens. Every
feature stays; what is used most is nearest.

- **Common things first**: the cover at the top of the form, then the fields
  used most; the others under "More". For music, in this order: title, artist,
  album, album artist (the same for the whole album, so beside it), year,
  genre, composer.
- **Small icons** for the tools beside the cover and in the boxes (the user's wish); a
  long press says what each does. Save, Discard and Edit tags keep their words.
- **Nothing hidden behind a gesture only**: whatever a long-press does can also
  be reached from a visible button or menu.
- **Within reach**: Save and the player at the bottom of the screen; buttons at
  least 48 dp.
- **Clear about many files**: "12 songs selected" always in sight, and Save says
  how many files it will change.
- **Safe to try**: after Save, a message with **Undo**; leaving with unsaved
  changes asks first.
- **Help where it's needed**: a short first-start page that says why a folder is
  asked for; empty lists say what to do next; errors in plain words, with the
  button that fixes them.
- **Never stuck**: long work shows its progress and leaves the app usable; Back
  always goes one step back.
- **For everyone**: works with large text and TalkBack, and with good contrast
  in both themes.

Before the screens are built, the main ones (start, file list, edit, cover
search) are drawn for phone and tablet, for you to look at and change.

### 4. Testing

- Core: the existing tests, plus the damaged-file run, on the Android build
  (run on the emulator).
- App: Compose UI tests for open, edit, save, undo.
- On Android 12 and on the newest Android.
- On phone and tablet emulators, upright and on their side, and in split screen.
- By hand on a real phone, and a real tablet if there is one, on copies of real music: MP3, FLAC, M4A, M4B, OGG,
  Opus, MKV, MP4; files on the SD card as well as internal storage.

### 5. Google Play

1. In Play Console: create the app (package name, for example
   `com.saravix.halotagsmith`, matching the desktop settings folder).
2. Store listing:
   - the 512 × 512 icon (we have it);
   - a 1024 × 500 feature graphic;
   - phone and tablet screenshots;
   - short and full descriptions.
3. A privacy policy page. Tagsmith keeps no account and sends nothing by itself,
   but the online lookups send names to Wikipedia, MusicBrainz and the cover
   sites. Also the Data safety form, which says the same.
4. Build with `-Pstore=play`: Tagsmith must not update itself there. Build a signed **App Bundle** (`.aab`); use Play App Signing with an upload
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
5. Every line of the checklist ticked, then testing (step 4), closed test, production (step 5).

## Decided

- Nothing from the desktop app is left out: music, audiobooks and video are all
  in the first public release.
- Phones and tablets are both supported from the first public release.
- The screens are made to be easier to use than the desktop's, without dropping
  a feature.
- Android 12 (API 31) is the oldest version supported; newer ones all work.
- The app is free, with no paid unlock.
- The Google Play developer account is a personal one.

## Decisions for you

- Was the Play account made after 13 November 2023? If so, the closed test with
  12 testers for 14 days is needed before the public release.
