# Changelog

What changed in each Halo Tagsmith release, newest first. Each section becomes the notes of its GitHub release; the release adds the list of merged pull requests under it.

Add a line under the top heading (the version `dev` carries) with every change a user would notice. A pull request from `dev` into `main` can't merge while that section is empty, and after a release the version bump adds the next empty heading.

## 0.1.5

- **Damaged tags no longer stop anything.** One bad date or a wrong size made the whole file "Damaged", so nothing in it could be seen or changed. Now everything that can still be read is shown, and saving puts the rest right. This always happens, so the setting *Mend damaged files* is gone.
- **Track and disc numbers written as "1/7"** in FLAC, OGG and Opus files are shown, with their totals. Changing the number keeps the total.
- Saving compares the sound before it writes. In rare cases an OGG, Opus, FLAC or MP3 file could be damaged by a save. The producer, engineer, arranger and mixer named in an MP3 also stay; saving used to remove them.
- Android: the app icon is as large as those of Halo Music and Halo Books beside it.
- Windows: the desktop shortcut, the Start menu and Explorer show Tagsmith's icon, no longer a blank window.

## 0.1.4

- Settings has a card for Halo Music Player: it opens the player, or its download page when it isn't installed.

## 0.1.3

- The app icon is redrawn, on the desktop and on Android: a shorter flag on the note, a price tag in one line with its stem, and three thicker blue lines.

## 0.1.2

- Tagsmith updates itself, on the desktop and on Android. When a new version is out, a bar offers it: what is new, update, or later. Nothing is installed before you say so. New versions come from Tagsmith's page on GitHub, and every download is checked. The Windows setup and the AppImage are replaced and started again; for the `.msi`, `.deb`, `.rpm` and on Android the system's installer opens; on macOS the download page.
- Settings has an Updates section: look for new versions at the start (on), offer previews too (off), and a button to look now. This version still has to be installed by hand once.
- Versions say what they are: "0.1.2 (Stable)" or "0.1.2 (Preview 7)", in the app and on GitHub.
- The window shows Tagsmith's icon on Linux and Windows, no longer the system's stand-in. The `.rpm` also adds Tagsmith to the applications menu.
- Only one Tagsmith runs at a time. Started again, or with another folder, the window that is open comes to the front.
- The app icon is larger on the desktop: it filled little of its square and looked small beside others.

## 0.1.1

- Halo Tagsmith for **Android** (12 and newer), on phones and tablets, with everything the desktop app does. Pick a folder once and edit its music, audiobooks and videos. Two APKs: ARMv8 for nearly every phone, ARMv7 for old 32-bit ones.
- Large folders open quickly on Android: only the part of a song with its tags is read, not the whole file. The bar counts live: the files found, then how many of them are read.
- Suggested titles for videos, from the folder and file names: show, season, episode and title for a series, also in its audio and subtitle names, and the title and year of a film. Look at them first, then use them.
- The name of a video's picture track can be edited, beside those of its audio and subtitles. Players show it: Jellyfin in its Video line, where a site's name often stands. Tagsmith then suggests the title instead.
- Site names with any country's ending ("www.site.de") are recognised, and taking one out of "[DD+5.1 - www.site.de]" leaves no dash behind.
- Lists of videos show the file name first.
- A video's IMDb ID is kept in its comment. An option, off at first, puts it in the file name too.
- More ways to separate names, in Settings: the word "and", and any characters or words of your own.
- MP3s that couldn't be saved ("No format could be determined"): what was left of an older tag between the tag and the sound becomes empty room in the tag. The sound isn't moved or touched. MP3s with two tags, or a lot of empty room after the tag, save too.
- Songs that showed about 20 minutes in the player now show their real length: it comes from the file's own frame count, not the decoder's guess.
- Some healthy AAC files (`.aac`) were called damaged and couldn't be read or saved, when their sound happened to look like the start of a frame. They open and save now, and the sound stays the same.
- Files that other programs left with junk in front (MP3, AAC, FLAC, Ogg, Opus, WAV, AIFF) or after the end (M4A, M4B) can be saved: the junk is cut off, the sound stays the same. When a file can't be read at all because of it, **Repair** does this.
- The online cover search for music and audiobooks has a **Year** box, filled from the file's Year tag. Covers of that year's release come first; the others still show, as the year in a file is sometimes a re-release's. Clear it to search any year.
- A **Settings** page (the gear at the top right). Every option starts as Tagsmith worked so far, and all of them can be changed: theme; which characters separate names (comma, semicolon, bar, ampersand, colon, slash) and what is written between them when saving; tidying a saved file's other names; name suggestions while typing; pointing out tags that look wrong; how videos are saved; mending damaged files; the language of covers; the TMDB key; the player's volume; the lists of recent folders. **Reset to defaults** puts every option back; your folders and TMDB key stay.
- A new app icon, drawn as SVG: lines of tags in two-tone blue, and a pink music note whose head is a price tag.
- Names are saved with ";" between them, the separator most players (Android ones too) split on; Settings has others. Type them with a comma, `|`, `&`, `:` or `;`: Saving writes ";". The other name fields of a file you save are tidied the same way.
- Clearer messages for files that can't be read or saved: an empty file, a damaged or cut-short file, or a file named as the wrong kind ("This is really an M4A file, named .mp3. Rename it to .m4a").
- Tagsmith is now a working tag editor: open a folder and edit the tags of its music and audiobooks. Every change is written into the files.
- Filter by any field, tick a group of names (**Similar** finds other spellings) and rename them all at once.
- Edit any number of selected files together, swap covers for songs or whole albums, and set the title and number of each song or chapter in one list.
- MP3s with a malformed date in their tags open and can be edited; the date is corrected when you save them. Full dates in older (ID3v2.3) tags are kept.
- Drag the dividers in the list's header to resize columns (double-click one to reset); the widths are remembered.
- Start by choosing Music, Audiobooks or Video. Each has its own list of folders opened before; × takes one off the list, and Browse opens another. A folder opened as Audiobooks shows its files there even when none has the genre Audiobook.
- Edit the tags of videos (MKV, WebM, MP4, M4V, MOV) and the names of their audio and subtitle tracks. Picture and sound stay exactly as they are. Save through a checked copy, or directly in the file.
- Change a video's title and the same words in its audio and subtitle names change with it. You see the new names first, can type others, or untick it. One click takes the file's name as the title.
- Listen to the selected song or chapter in the editor (Space plays and pauses).
- See and change the file name in the editor, or copy it from the title. Subtitle files beside a video are renamed with it.
- **Rename files…** names all files of an audiobook by one pattern with their number, and sets the chapter titles and numbers to match.
- Find covers and posters online: choose the right film, album or book from a list with year and language, then its picture. Or paste the link of a picture or of a page that shows one.
- New covers and posters follow Halo Music Player's rules, wherever they come from: a JPEG of at most 750 × 750 pixels and under 500 KB, at the best quality that fits. WebP, GIF and BMP pictures can be used too.
- The cover is shown large in the editor; double-click it to see it as large as the window. Crop the old or the new cover at any time: 1:1 or free for music and audiobooks, vertical (2:3), horizontal (16:9) or free for videos.
- The online search for videos shows vertical and horizontal pictures, and finds a film or series by its IMDb ID or link.
- Suggestions for the selected files: tags with odd characters (site names, "320kbps", underscores, broken letters), album artists that differ from the rest of the album, and video audio and subtitle names without the video's title ("Other.Film.YTS", language Tamil → "Don - Tamil", keeping 5.1, SDH, Forced and the like). Take each one, all of them, or say it's right as it is.
- Right-click a file in the list: play it, or show and select every file with the same album, artist, album artist, composer, genre, year or any other tag it has; each name of a list on its own. The filter list switches to that field with the name ticked, as if picked there. Ctrl+click adds to what is shown.
- The player stays at the top of the form with several files selected too, and plays the first.
- Volume for the player: a slider beside it, kept for the next start.
- Names already known are offered while you type, each field with its own: Composer only suggests composers. Also for the second and later names, after a comma, ";", "&" or "|", without the ones typed already.
- **Names** page: the names of every folder you open, remembered in a file of their own. When you press the button, new names are looked up online and other spellings suggested; the one you pick is kept, and can be written into the folder's files at once.
- A poster attached to an MKV under any name is shown, kept and replaced as its cover.
- Undo any save, see changes made outside Tagsmith by themselves, and pick a light or dark theme.

## 0.1.0

- First preview: an empty Halo Tagsmith window, with installers for Windows, Linux and macOS.
- Free software under the GPL-3.0-or-later license.
