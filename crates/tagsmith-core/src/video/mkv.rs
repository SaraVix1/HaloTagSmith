//! Matroska (MKV) and WebM: nested elements of id, size and content. The
//! file is one `Segment`: some metadata elements, the `Cluster`s with picture
//! and sound, then more metadata. Positions are stored relative to the
//! segment, so clusters must not move.
//!
//! The metadata before the first cluster is laid out again in the space it
//! has (there is usually a gap left for this). What doesn't fit goes to the end
//! of the file, where the index at the start (`SeekHead`) points to it.

use std::fs::File;

use halo_tags::{Field, Kind, Value};

use super::{mime, read_at, set_date, Edit, Info, Plan, Track, TrackKind, MAX_META};

const EBML: u32 = 0x1A45DFA3;
const DOC_TYPE: u32 = 0x4282;
const SEGMENT: u32 = 0x18538067;
const SEEK_HEAD: u32 = 0x114D9B74;
const INFO: u32 = 0x1549A966;
const TRACKS: u32 = 0x1654AE6B;
const TAGS: u32 = 0x1254C367;
const ATTACHMENTS: u32 = 0x1941A469;
const CHAPTERS: u32 = 0x1043A770;
const CUES: u32 = 0x1C53BB6B;
const CLUSTER: u32 = 0x1F43B675;
const VOID: u32 = 0xEC;
const CRC: u32 = 0xBF;

const TITLE: u32 = 0x7BA9;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NAME: u32 = 0x536E;
const TAG: u32 = 0x7373;
const TARGETS: u32 = 0x63C0;
const TARGET_LEVEL: u32 = 0x68CA;
const SIMPLE: u32 = 0x67C8;
const TAG_NAME: u32 = 0x45A3;
const TAG_STRING: u32 = 0x4487;
const ATTACHED: u32 = 0x61A7;
const FILE_NAME: u32 = 0x466E;
const FILE_MIME: u32 = 0x4660;
const FILE_DATA: u32 = 0x465C;
const FILE_UID: u32 = 0x46AE;

const DAMAGED: &str = "This video's metadata is damaged.";

// ── Elements ──────────────────────────────────────────────────────────────────

/// Id, header length and content size (`None` = unknown) at the start of `b`.
fn header(b: &[u8]) -> Option<(u32, usize, Option<u64>)> {
    let first = *b.first()?;
    let n = first.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = b.get(..n)?.iter().fold(0, |v, x| v << 8 | *x as u32);
    let first = *b.get(n)?;
    let w = first.leading_zeros() as usize + 1;
    if w > 8 {
        return None;
    }
    let raw = b.get(n..n + w)?.iter().fold(0, |v, x| v << 8 | *x as u64);
    let size = raw & ((1 << (7 * w)) - 1);
    Some((id, n + w, (size != (1 << (7 * w)) - 1).then_some(size)))
}

fn id_bytes(id: u32) -> Vec<u8> {
    id.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect()
}

fn size_bytes(n: u64, width: usize) -> Vec<u8> {
    let v = n | 1 << (7 * width);
    v.to_be_bytes()[8 - width..].to_vec()
}

fn make(id: u32, body: &[u8]) -> Vec<u8> {
    let n = body.len() as u64;
    let width = (1..8).find(|w| n < (1 << (7 * w)) - 1).unwrap_or(8);
    let mut b = id_bytes(id);
    b.extend(size_bytes(n, width));
    b.extend(body);
    b
}

fn make_uint(id: u32, n: u64) -> Vec<u8> {
    let b = n.to_be_bytes();
    make(id, &b[(n.leading_zeros() as usize / 8).min(7)..])
}

#[derive(Debug, Clone, Copy)]
struct El<'a> {
    id: u32,
    raw: &'a [u8],
    body: &'a [u8],
}

fn children(mut b: &[u8]) -> Result<Vec<El<'_>>, String> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let (id, head, size) = header(b).ok_or(DAMAGED)?;
        let end = usize::try_from(size.ok_or(DAMAGED)?).ok().and_then(|s| s.checked_add(head)).ok_or(DAMAGED)?;
        let raw = b.get(..end).ok_or(DAMAGED)?;
        out.push(El { id, raw, body: &raw[head..] });
        b = &b[end..];
    }
    Ok(out)
}

fn child(b: &[u8], id: u32) -> Option<&[u8]> {
    children(b).ok()?.into_iter().find(|e| e.id == id).map(|e| e.body)
}

fn uint(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, x| n << 8 | *x as u64)
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_end_matches('\0').to_string()
}

/// The children of `b` except those `gone` says (and checksums and gaps, which
/// a rewritten element can do without), then `more`.
fn without(b: &[u8], gone: impl Fn(&El) -> bool, more: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(b.len() + more.len());
    for e in children(b)? {
        if !matches!(e.id, VOID | CRC) && !gone(&e) {
            out.extend(e.raw);
        }
    }
    out.extend(more);
    Ok(out)
}

// ── The segment ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
struct Top {
    id: u32,
    start: u64,
    body: u64,
    end: u64,
}

struct Segment {
    webm: bool,
    /// Where its size field is, how wide, and whether it holds a size.
    size_at: u64,
    size_width: usize,
    sized: bool,
    body: u64,
    end: u64,
    file_end: u64,
}

fn head_at(f: &mut File, at: u64, end: u64) -> Result<(u32, u64, Option<u64>), String> {
    let b = read_at(f, at, 12.min(end - at))?;
    let (id, head, size) = header(&b).ok_or(DAMAGED)?;
    Ok((id, at + head as u64, size))
}

fn segment(f: &mut File) -> Result<Segment, String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let not = "This isn't really an MKV / WebM video.";
    if len < 12 {
        return Err(not.into());
    }
    let (id, body, size) = head_at(f, 0, len).map_err(|_| not)?;
    let size = size.filter(|s| id == EBML && *s < 4096).ok_or(not)?;
    let webm = child(&read_at(f, body, size)?, DOC_TYPE).is_some_and(|d| text(d) == "webm");
    let mut at = body + size;
    while at < len {
        let (id, body, size) = head_at(f, at, len)?;
        if id == SEGMENT {
            let end = size.map_or(len, |s| body + s);
            if end > len {
                return Err("The video is incomplete: it ends too early.".into());
            }
            return Ok(Segment { webm, size_at: at + 4, size_width: (body - at - 4) as usize, sized: size.is_some(), body, end, file_end: len });
        }
        at = body + size.ok_or(DAMAGED)?;
    }
    Err(not.into())
}

fn is_top(id: u32) -> bool {
    matches!(id, SEEK_HEAD | INFO | TRACKS | TAGS | ATTACHMENTS | CHAPTERS | CUES | CLUSTER)
}

/// The segment's elements; only up to the first cluster unless `all`.
fn tops(f: &mut File, s: &Segment, all: bool) -> Result<Vec<Top>, String> {
    let mut out = Vec::new();
    let mut at = s.body;
    while at < s.end {
        let (id, body, size) = head_at(f, at, s.end)?;
        if id == CLUSTER && !all {
            break;
        }
        let end = match size {
            Some(n) => body + n,
            // Live recordings: a cluster ends where the next element of the
            // segment starts.
            None if id == CLUSTER => {
                let mut p = body;
                while p < s.end {
                    let (id, body, size) = head_at(f, p, s.end)?;
                    if is_top(id) {
                        break;
                    }
                    p = body + size.ok_or(DAMAGED)?;
                }
                p
            }
            None => return Err(DAMAGED.into()),
        };
        if end > s.end {
            return Err("The video is damaged or incomplete.".into());
        }
        out.push(Top { id, start: at, body, end });
        at = end;
    }
    Ok(out)
}

fn load(f: &mut File, t: &Top) -> Result<Vec<u8>, String> {
    if t.end - t.body > MAX_META {
        return Err("This video's metadata is too large.".into());
    }
    read_at(f, t.body, t.end - t.body)
}

pub(super) fn read(f: &mut File) -> Result<(Info, Option<Vec<u8>>), String> {
    let s = segment(f)?;
    let mut list = tops(f, &s, false)?;
    // Elements after the clusters, through the index at the start.
    for h in list.clone().iter().filter(|t| t.id == SEEK_HEAD) {
        let b = load(f, h)?;
        for seek in children(&b)?.iter().filter(|e| e.id == 0x4DBB) {
            let (Some(id), Some(pos)) = (child(seek.body, 0x53AB), child(seek.body, 0x53AC)) else { continue };
            let (id, at) = (uint(id) as u32, s.body.saturating_add(uint(pos)));
            if !matches!(id, INFO | TRACKS | TAGS | ATTACHMENTS) || at >= s.end || list.iter().any(|t| t.start == at) {
                continue;
            }
            if let Ok((found, body, Some(size))) = head_at(f, at, s.end) {
                if found == id && body + size <= s.end {
                    list.push(Top { id, start: at, body, end: body + size });
                }
            }
        }
    }
    let mut info = Info::default();
    let mut found = Vec::new();
    let mut cover = None;
    for t in &list {
        match t.id {
            INFO => info.tags.title = child(&load(f, t)?, TITLE).map(text).filter(|t| !t.is_empty()),
            TRACKS => {
                let b = load(f, t)?;
                info.tracks = children(&b)?.iter().filter(|e| e.id == TRACK_ENTRY).map(|e| track(e.body)).collect();
            }
            TAGS => found.extend(simple_tags(&load(f, t)?)?),
            ATTACHMENTS => {
                let b = load(f, t)?;
                cover = cover_in(&b)?.and_then(|e| child(e.body, FILE_DATA)).map(<[u8]>::to_vec);
            }
            _ => {}
        }
    }
    let get = |f: Field| -> Vec<String> {
        let hit = |(level, name): &(u64, &str)| -> Vec<String> {
            found.iter().filter(|(l, n, _)| l == level && n == name).map(|(.., v)| v.clone()).collect()
        };
        keys(f).iter().map(hit).find(|v| !v.is_empty()).unwrap_or_default()
    };
    let title = info.tags.title.take();
    for f in super::FIELDS {
        let v = get(f);
        let v = match f.kind() {
            Kind::List => Ok(Value::List(v)),
            _ => crate::names::from_text(f, &v.join("; ")),
        };
        if let Ok(v) = v {
            info.tags.set(f, v);
        }
    }
    info.tags.title = title.or(info.tags.title);
    info.tags.year = None;
    info.tags.original_date = None;
    set_date(&mut info.tags, get(Field::Year).into_iter().next());
    Ok((info, cover))
}

fn track(b: &[u8]) -> Track {
    let get = |id| child(b, id);
    let language = get(0x22B59D).or(get(0x22B59C)).map_or("eng".into(), text);
    Track {
        id: get(0xD7).map_or(0, uint),
        kind: match get(0x83).map_or(0, uint) {
            1 => TrackKind::Video,
            2 => TrackKind::Audio,
            0x11 => TrackKind::Subtitle,
            _ => TrackKind::Other,
        },
        language: if language == "und" { String::new() } else { language },
        codec: get(0x86).map(text).unwrap_or_default(),
        name: get(TRACK_NAME).map(text).unwrap_or_default(),
    }
}

// ── Tags ──────────────────────────────────────────────────────────────────────

/// Where a field is stored: level (70 = series, 60 = season, 50 = the movie or
/// episode) and name. The first is written, all are read and replaced.
fn keys(f: Field) -> &'static [(u64, &'static str)] {
    match f {
        // The title itself is in `Info`.
        Field::Title => &[(50, "TITLE")],
        Field::Series => &[(70, "TITLE"), (50, "SHOW")],
        Field::Disc => &[(60, "PART_NUMBER"), (50, "SEASON_NUMBER"), (50, "SEASON")],
        Field::SeriesPart => &[(50, "PART_NUMBER"), (50, "EPISODE_SORT"), (50, "EPISODE")],
        Field::Year | Field::OriginalDate => &[(50, "DATE_RELEASED"), (50, "DATE")],
        Field::Genres => &[(50, "GENRE")],
        Field::Conductor => &[(50, "DIRECTOR")],
        Field::Narrator => &[(50, "ACTOR")],
        Field::Artists => &[(50, "ARTIST")],
        Field::Album => &[(50, "ALBUM")],
        Field::Composers => &[(50, "COMPOSER")],
        Field::Publisher => &[(50, "PUBLISHER")],
        Field::Description => &[(50, "DESCRIPTION"), (50, "SYNOPSIS"), (50, "SUMMARY")],
        Field::Comment => &[(50, "COMMENT")],
        _ => &[],
    }
}

/// The level of a `Tag` about the whole video; `None` for one track, chapter
/// or attachment.
fn level(tag: &[u8]) -> Result<Option<u64>, String> {
    let Some(t) = child(tag, TARGETS) else { return Ok(Some(50)) };
    let list = children(t)?;
    if list.iter().any(|e| matches!(e.id, 0x63C5 | 0x63C9 | 0x63C4 | 0x63C6) && uint(e.body) != 0) {
        return Ok(None);
    }
    Ok(Some(list.iter().find(|e| e.id == TARGET_LEVEL).map_or(50, |e| uint(e.body))))
}

fn simple_name(simple: &[u8]) -> String {
    child(simple, TAG_NAME).map(text).unwrap_or_default().to_uppercase()
}

fn simple_tags(tags: &[u8]) -> Result<Vec<(u64, String, String)>, String> {
    let mut out = Vec::new();
    for t in children(tags)?.iter().filter(|e| e.id == TAG) {
        let Some(level) = level(t.body)? else { continue };
        for s in children(t.body)?.iter().filter(|e| e.id == SIMPLE) {
            if let Some(v) = child(s.body, TAG_STRING).map(text).filter(|v| !v.is_empty()) {
                out.push((level, simple_name(s.body), v));
            }
        }
    }
    Ok(out)
}

/// All tags with the edited ones replaced; empty when none are left.
fn edit_tags(tags: &[u8], edit: &Edit) -> Result<Vec<u8>, String> {
    let mut gone: Vec<(u64, &str)> = Vec::new();
    let mut add: Vec<(u64, &str, String)> = Vec::new();
    for f in super::FIELDS {
        if matches!(f, Field::Year | Field::OriginalDate) {
            continue;
        }
        let Some(values) = edit.texts(f) else { continue };
        gone.extend(keys(f));
        if f != Field::Title {
            add.extend(values.into_iter().map(|v| (keys(f)[0].0, keys(f)[0].1, v)));
        }
    }
    let now = simple_tags(tags)?;
    let dates = keys(Field::Year);
    let old = dates.iter().find_map(|(l, n)| now.iter().find(|(m, k, _)| m == l && k == n)).map(|(.., v)| v.clone());
    if let Some(date) = edit.date(old) {
        gone.extend(dates);
        add.extend(date.map(|d| (dates[0].0, dates[0].1, d)));
    }
    let mut out = Vec::new();
    for t in children(tags)?.iter().filter(|e| !matches!(e.id, VOID | CRC)) {
        let level = if t.id == TAG { level(t.body)? } else { None };
        let Some(level) = level else {
            out.extend(t.raw);
            continue;
        };
        // New ones join the first tag of their level.
        let mut more = Vec::new();
        add.retain(|(l, name, v)| {
            if *l == level {
                more.extend(simple(name, v));
            }
            *l != level
        });
        let drop = |e: &El| e.id == SIMPLE && gone.contains(&(level, simple_name(e.body).as_str()));
        let body = without(t.body, drop, &more)?;
        if children(&body)?.iter().any(|e| e.id == SIMPLE) {
            out.extend(make(TAG, &body));
        }
    }
    for l in [70, 60, 50] {
        let list: Vec<u8> = add.iter().filter(|(m, ..)| *m == l).flat_map(|(_, n, v)| simple(n, v)).collect();
        if !list.is_empty() {
            let kind = match l { 70 => "COLLECTION", 60 => "SEASON", _ => "MOVIE" };
            let targets = make(TARGETS, &[make_uint(TARGET_LEVEL, l), make(0x63CA, kind.as_bytes())].concat());
            out.extend(make(TAG, &[targets, list].concat()));
        }
    }
    Ok(out)
}

fn simple(name: &str, value: &str) -> Vec<u8> {
    let parts = [make(TAG_NAME, name.as_bytes()), make(0x447A, b"und"), make_uint(0x4484, 1), make(TAG_STRING, value.as_bytes())];
    make(SIMPLE, &parts.concat())
}

/// The attached picture that is the cover: the one named so, else the first
/// (files often have a "poster.jpg").
fn cover_in(attachments: &[u8]) -> Result<Option<El<'_>>, String> {
    let get = |e: &El, id| child(e.body, id).map(text).unwrap_or_default().to_lowercase();
    let mut all = children(attachments)?;
    all.retain(|e| e.id == ATTACHED && matches!(get(e, FILE_MIME).as_str(), "image/jpeg" | "image/jpg" | "image/png" | "image/webp"));
    let named = all.iter().position(|e| matches!(get(e, FILE_NAME).as_str(), "cover.jpg" | "cover.jpeg" | "cover.png"));
    Ok(all.into_iter().nth(named.unwrap_or(0)))
}

// ── Planning ──────────────────────────────────────────────────────────────────

/// A gap of exactly `n` bytes (at least 2): only its header.
fn void(n: u64) -> Vec<u8> {
    let mut b = vec![VOID as u8];
    match n {
        0..=127 => b.extend(size_bytes(n - 2, 1)),
        _ => b.extend(size_bytes(n - 9, 8)),
    }
    b
}

fn seek_head(entries: &[(u32, u64)]) -> Vec<u8> {
    // Positions always take 8 bytes, so the length depends on their number only.
    let one = |(id, pos): &(u32, u64)| make(0x4DBB, &[make(0x53AB, &id_bytes(*id)), make(0x53AC, &pos.to_be_bytes())].concat());
    make(SEEK_HEAD, &entries.iter().flat_map(one).collect::<Vec<_>>())
}

pub(super) fn plan(f: &mut File, edit: &Edit) -> Result<Plan, String> {
    let s = segment(f)?;
    let list = tops(f, &s, true)?;
    let first_cluster = list.iter().position(|t| t.id == CLUSTER).unwrap_or(list.len());

    // The new content of the elements that change (empty = remove it).
    let mut new: Vec<(u32, Vec<u8>)> = Vec::new();
    let all = |f: &mut File, id: u32| -> Result<Vec<u8>, String> {
        let mut b = Vec::new();
        for t in list.iter().filter(|t| t.id == id) {
            b.extend(load(f, t)?);
        }
        Ok(b)
    };
    if let Some(t) = edit.texts(Field::Title) {
        let title = t.first().map(|t| make(TITLE, t.as_bytes())).unwrap_or_default();
        new.push((INFO, without(&all(f, INFO)?, |e| e.id == TITLE, &title)?));
    }
    if !edit.tracks.is_empty() {
        let mut out = Vec::new();
        for e in children(&all(f, TRACKS)?)?.iter().filter(|e| !matches!(e.id, VOID | CRC)) {
            let id = child(e.body, 0xD7).map_or(0, uint);
            match edit.tracks.iter().find(|(t, _)| e.id == TRACK_ENTRY && *t == id) {
                Some((_, name)) => {
                    let name = if name.is_empty() { Vec::new() } else { make(TRACK_NAME, name.as_bytes()) };
                    out.extend(make(TRACK_ENTRY, &without(e.body, |c| c.id == TRACK_NAME, &name)?));
                }
                None => out.extend(e.raw),
            }
        }
        new.push((TRACKS, out));
    }
    if edit.fields.iter().any(|(f, _)| *f != Field::Cover) {
        let old = all(f, TAGS)?;
        let tags = edit_tags(&old, edit)?;
        if tags != old {
            new.push((TAGS, tags));
        }
    }
    if let Some(cover) = edit.cover()? {
        if s.webm && cover.is_some() {
            return Err("WebM videos can't hold a cover.".into());
        }
        let more = cover.map(|c| {
            let (ext, kind) = mime(&c);
            let parts = [
                make(FILE_NAME, format!("cover.{ext}").as_bytes()),
                make(FILE_MIME, kind.as_bytes()),
                make_uint(FILE_UID, crate::edit::hash(&c) | 1),
                make(FILE_DATA, &c),
            ];
            make(ATTACHED, &parts.concat())
        });
        let old = all(f, ATTACHMENTS)?;
        let gone = cover_in(&old)?.map(|e| e.raw.as_ptr());
        new.push((ATTACHMENTS, without(&old, |e| Some(e.raw.as_ptr()) == gone, &more.unwrap_or_default())?));
    }
    let changed = |id: u32| new.iter().any(|(n, _)| *n == id);

    // The start of the file, up to the first cluster, in its old order.
    let room = list.get(first_cluster).map_or(s.end, |c| c.start) - s.body;
    let mut head: Vec<(u32, Vec<u8>)> = Vec::new();
    for t in &list[..first_cluster] {
        if matches!(t.id, SEEK_HEAD | VOID | CRC) || changed(t.id) && head.iter().any(|(id, _)| *id == t.id) {
            continue;
        }
        let body = match new.iter().find(|(id, _)| *id == t.id) {
            Some((_, b)) if b.is_empty() => continue,
            Some((_, b)) => make(t.id, b),
            None if t.end - t.start > MAX_META => return Err("This video's metadata is too large.".into()),
            None => read_at(f, t.start, t.end - t.start)?,
        };
        head.push((t.id, body));
    }
    for (id, b) in &new {
        if !b.is_empty() && !head.iter().any(|(h, _)| h == id) {
            head.push((*id, make(*id, b)));
        }
    }

    // After the first cluster: what stays, and what becomes a gap.
    let (mut stay, mut gaps) = (Vec::new(), Vec::new());
    for t in &list[first_cluster..] {
        if t.id == VOID || changed(t.id) || t.id == SEEK_HEAD {
            gaps.push(*t);
        } else {
            stay.push(*t);
        }
    }
    let stay_end = stay.iter().map(|t| t.end).max().unwrap_or(s.body + room);

    // Move elements to the end until the rest fits. Tracks last: some simple
    // players only look for them at the start.
    let mut moved: Vec<(u32, Vec<u8>)> = Vec::new();
    let index: Vec<&Top> = stay.iter().filter(|t| !matches!(t.id, CLUSTER | CRC)).collect();
    let count = head.len() + index.len();
    let index_len = seek_head(&vec![(TAGS, 0); count]).len() as u64;
    loop {
        let used = index_len + head.iter().map(|(_, b)| b.len() as u64).sum::<u64>();
        if used == room || used + 2 <= room {
            break;
        }
        const LEAVE_FIRST: [u32; 6] = [TAGS, ATTACHMENTS, CUES, CHAPTERS, INFO, TRACKS];
        let Some(i) = LEAVE_FIRST.iter().find_map(|id| head.iter().position(|(h, _)| h == id)) else {
            return Err("There is no room for the new tags in this video.".into());
        };
        moved.push(head.remove(i));
    }
    if !moved.is_empty() && s.end != s.file_end {
        return Err("This video can't be extended: there is other data after it.".into());
    }

    let mut entries = Vec::new();
    let mut at = index_len;
    for (id, b) in &head {
        entries.push((*id, at));
        at += b.len() as u64;
    }
    let used = at;
    let mut tail = Vec::new();
    for (id, b) in &moved {
        entries.push((*id, stay_end - s.body + tail.len() as u64));
        tail.extend(b);
    }
    entries.extend(index.iter().map(|t| (t.id, t.start - s.body)));

    let mut start = seek_head(&entries);
    if start.len() as u64 != index_len {
        return Err("The video's index couldn't be rebuilt.".into());
    }
    head.iter().for_each(|(_, b)| start.extend(b));
    if used < room {
        start.extend(void(room - used));
    }
    let mut patches = vec![(s.body, start)];
    let mut end = s.end;
    // Gaps at the end are overwritten by what was moved there, or cut off.
    let cut = s.end == s.file_end;
    if cut && (!moved.is_empty() || stay_end < s.end) {
        end = stay_end + tail.len() as u64;
        if !tail.is_empty() {
            patches.push((stay_end, tail));
        }
    }
    for g in &gaps {
        if g.id != VOID && (!cut || g.start < stay_end) {
            patches.push((g.start, void(g.end - g.start)));
        }
    }
    if s.sized && end != s.end {
        let size = end - s.body;
        if s.size_width < 8 && size >= (1 << (7 * s.size_width)) - 1 {
            return Err("There is no room for the new tags in this video.".into());
        }
        patches.push((s.size_at, size_bytes(size, s.size_width)));
    }
    let len = if end == s.end { s.file_end } else { end };
    let mut media = vec![(0, s.size_at)];
    media.extend(stay.iter().map(|t| (t.start, t.end)));
    Ok(Plan { patches, len, media })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_gaps() {
        for n in [0, 1, 126, 127, 128, 16382, 16383, 70000] {
            let e = make(TAGS, &vec![7; n]);
            let (id, head, size) = header(&e).unwrap();
            assert_eq!((id, size, head + n), (TAGS, Some(n as u64), e.len()));
        }
        for n in [2, 3, 127, 128, 129, 5000] {
            let (id, head, size) = header(&void(n)).unwrap();
            assert_eq!((id, head as u64 + size.unwrap()), (VOID, n));
        }
        assert_eq!(header(&[0xec, 0xff]).unwrap().2, None);
        assert!(children(&[0xec, 0x85, 0]).is_err());
        assert_eq!(make_uint(FILE_UID, 0), [0x46, 0xae, 0x81, 0]);
    }
}
