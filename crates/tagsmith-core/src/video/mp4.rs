//! MP4, M4V and MOV: boxes ("atoms") of size, type and content. Everything
//! edited is inside `moov`. The media data (`mdat`) is found through absolute
//! offsets stored in `moov`, so it must not move: `moov` is rewritten where it
//! is, or at the end of the file with its old place marked `free`.

use std::fs::File;

use halo_tags::{Field, Tags};

use super::{mime, read_at, set_date, Edit, Info, Plan, Track, TrackKind, MAX_META};

type Kind = [u8; 4];

/// A box within a slice: `body..end` is its content.
#[derive(Debug, Clone, Copy)]
struct Part {
    kind: Kind,
    start: usize,
    body: usize,
    end: usize,
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The boxes in `b`, and where they end (some containers close with zeros).
fn parts(b: &[u8]) -> Result<(Vec<Part>, usize), String> {
    let mut out = Vec::new();
    let mut at = 0;
    while b.len() - at >= 8 {
        let size = u32_at(b, at).unwrap_or(0) as u64;
        let kind: Kind = b[at + 4..at + 8].try_into().unwrap_or_default();
        let (head, size) = match size {
            0 if b[at..].iter().all(|x| *x == 0) => break,
            0 => (8, (b.len() - at) as u64),
            1 if b.len() - at >= 16 => (16, u64::from_be_bytes(b[at + 8..at + 16].try_into().unwrap_or_default())),
            n => (8, n),
        };
        if size < head as u64 || size > (b.len() - at) as u64 {
            return Err("This video's metadata is damaged.".into());
        }
        out.push(Part { kind, start: at, body: at + head, end: at + size as usize });
        at += size as usize;
    }
    Ok((out, at))
}

fn make(kind: &Kind, body: &[u8]) -> Vec<u8> {
    let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    b.extend(kind);
    b.extend(body);
    b
}

fn find<'a>(b: &'a [u8], path: &[&Kind]) -> Option<&'a [u8]> {
    let Some((first, rest)) = path.split_first() else { return Some(b) };
    let p = parts(b).ok()?.0.into_iter().find(|p| p.kind == **first)?;
    find(&b[p.body..p.end], rest)
}

/// `b` with each box replaced by what `f` returns for it (`None` = as is, empty
/// = gone), then `more`, then whatever closed the container.
fn map(b: &[u8], mut f: impl FnMut(Part, &[u8]) -> Result<Option<Vec<u8>>, String>, more: &[u8]) -> Result<Vec<u8>, String> {
    let (list, end) = parts(b)?;
    let mut out = Vec::with_capacity(b.len() + more.len());
    for p in list {
        match f(p, &b[p.body..p.end])? {
            Some(new) => out.extend(new),
            None => out.extend(&b[p.start..p.end]),
        }
    }
    out.extend(more);
    out.extend(&b[end..]);
    Ok(out)
}

// ── The file's top level ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
struct Top {
    kind: Kind,
    start: u64,
    body: u64,
    end: u64,
    /// Size 0: "up to the end of the file".
    open: bool,
}

fn top(f: &mut File) -> Result<(Vec<Top>, u64), String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= len {
        let h = read_at(f, at, 16.min(len - at))?;
        let kind: Kind = h[4..8].try_into().unwrap_or_default();
        let (head, size, open) = match u32_at(&h, 0).unwrap_or(0) {
            0 => (8, len - at, true),
            1 if h.len() == 16 => (16, u64::from_be_bytes(h[8..].try_into().unwrap_or_default()), false),
            n => (8, n as u64, false),
        };
        if size < head || size > len - at || (at == 0 && !kind.iter().all(|c| (0x20..0x7f).contains(c))) {
            return Err("The file is damaged or incomplete, or isn't really an MP4 / MOV video.".into());
        }
        out.push(Top { kind, start: at, body: at + head, end: at + size, open });
        at += size;
    }
    if at != len {
        return Err("The file is damaged or incomplete.".into());
    }
    Ok((out, len))
}

fn moov(f: &mut File) -> Result<(Vec<Top>, u64, usize, Vec<u8>), String> {
    let (tops, len) = top(f)?;
    let i = tops.iter().position(|t| &t.kind == b"moov").ok_or("The video has no index (moov): it looks incomplete.")?;
    let t = tops[i];
    if t.end - t.body > MAX_META {
        return Err("This video's index is too large.".into());
    }
    let body = read_at(f, t.body, t.end - t.body)?;
    if find(&body, &[b"cmov"]).is_some() {
        return Err("Compressed QuickTime indexes aren't supported.".into());
    }
    Ok((tops, len, i, body))
}

pub(super) fn plan(f: &mut File, edit: &Edit) -> Result<Plan, String> {
    let (tops, len, i, body) = moov(f)?;
    let new = make(b"moov", &edit_moov(&body, edit)?);
    let n = new.len() as u64;
    let is_free = |t: &Top| matches!(&t.kind, b"free" | b"skip");
    let old = tops[i];
    // `moov` and the free space after it.
    let mut next = i + 1;
    while tops.get(next).is_some_and(is_free) {
        next += 1;
    }
    let end = tops[next - 1].end;
    let media = tops.iter().enumerate().filter(|(j, t)| *j != i && !is_free(t)).map(|(_, t)| (t.start, t.end)).collect();
    let room = end - old.start;
    let (patches, len) = if end == len {
        (vec![(old.start, new)], old.start + n)
    } else if n == room || n + 8 <= room {
        let mut bytes = new;
        if n < room {
            // Only the header: what is in a free box doesn't matter.
            bytes.extend(u32::try_from(room - n).map_err(|_| "The free space is too large.")?.to_be_bytes());
            bytes.extend(b"free");
        }
        (vec![(old.start, bytes)], len)
    } else {
        if tops.iter().any(|t| &t.kind == b"moof") {
            return Err("This is a streaming (fragmented) MP4 with no room for longer tags.".into());
        }
        if tops.last().is_some_and(|t| t.open) {
            return Err("This video can't be extended: its last part has no size.".into());
        }
        (vec![(len, new), (old.start + 4, b"free".to_vec())], len + n)
    };
    Ok(Plan { patches, len, media })
}

pub(super) fn read(f: &mut File) -> Result<(Info, Option<Vec<u8>>), String> {
    let (_, _, _, body) = moov(f)?;
    let tracks = parts(&body)?.0.into_iter().filter(|p| &p.kind == b"trak").map(|p| track(&body[p.body..p.end]));
    let tracks = tracks.collect::<Option<Vec<_>>>().ok_or("This video's metadata is damaged.")?;
    let (tags, cover) = read_tags(find(&body, &[b"udta"]).unwrap_or(&[]))?;
    Ok((Info { tags, tracks }, cover))
}

fn edit_moov(moov: &[u8], edit: &Edit) -> Result<Vec<u8>, String> {
    let tags = !edit.fields.is_empty();
    let has = find(moov, &[b"udta"]).is_some();
    let more = if tags && !has { make(b"udta", &edit_udta(&[], edit)?) } else { Vec::new() };
    let mut done = false;
    map(
        moov,
        |p, b| match &p.kind {
            b"udta" if tags && !done => {
                done = true;
                Ok(Some(make(b"udta", &edit_udta(b, edit)?)))
            }
            b"trak" => {
                let id = find(b, &[b"tkhd"]).and_then(track_id);
                match edit.tracks.iter().find(|(t, _)| Some(*t) == id) {
                    Some((_, name)) => Ok(Some(make(b"trak", &edit_track(b, name)?))),
                    None => Ok(None),
                }
            }
            _ => Ok(None),
        },
        &more,
    )
}

// ── Tracks ────────────────────────────────────────────────────────────────────

fn track_id(tkhd: &[u8]) -> Option<u64> {
    u32_at(tkhd, if tkhd.first()? == &1 { 20 } else { 12 }).map(u64::from)
}

/// `hdlr`: flags 4, 4, type 4, reserved 12, then the name: up to a zero in
/// MP4, after a length byte in QuickTime.
fn handler_name(hdlr: &[u8]) -> Option<String> {
    let b = hdlr.get(24..)?;
    let b = match hdlr.get(4..8)? {
        b"mhlr" => b.get(1..1 + *b.first()? as usize)?,
        _ => b.split(|c| *c == 0).next()?,
    };
    Some(String::from_utf8_lossy(b).trim().to_string())
}

/// Names that programs put there by themselves.
fn is_default(name: &str) -> bool {
    let n = name.to_lowercase();
    ["handler", "core media", "gpac", "l-smash", "iso media", "mainconcept", "bento4", "apple "].iter().any(|d| n.contains(d))
}

fn track(trak: &[u8]) -> Option<Track> {
    let hdlr = find(trak, &[b"mdia", b"hdlr"])?;
    let kind = match hdlr.get(8..12)? {
        b"vide" => TrackKind::Video,
        b"soun" => TrackKind::Audio,
        b"sbtl" | b"subt" | b"text" | b"clcp" | b"subp" => TrackKind::Subtitle,
        _ => TrackKind::Other,
    };
    let own = find(trak, &[b"udta", b"name"]).map(|n| String::from_utf8_lossy(n).trim_matches('\0').to_string());
    let name = own.or_else(|| handler_name(hdlr).filter(|n| !is_default(n))).unwrap_or_default();
    let mdhd = find(trak, &[b"mdia", b"mdhd"])?;
    let at = if mdhd.first()? == &1 { 32 } else { 20 };
    let code = u16::from_be_bytes(mdhd.get(at..at + 2)?.try_into().ok()?);
    // Three letters of 5 bits; smaller values are old Macintosh codes (MOV).
    let language = match code {
        0 => "eng".into(),
        1..=0x3ff => MAC_LANGUAGES.iter().find(|(c, _)| *c == code).map(|(_, l)| l.to_string()).unwrap_or_default(),
        0x400..=0x7ffe => [10, 5, 0].map(|s| ((code >> s & 31) as u8 + 0x60) as char).iter().collect(),
        _ => String::new(),
    };
    let stsd = find(trak, &[b"mdia", b"minf", b"stbl", b"stsd"]);
    let codec = stsd.and_then(|s| s.get(12..16)).map(|c| String::from_utf8_lossy(c).trim().to_string()).unwrap_or_default();
    let id = find(trak, &[b"tkhd"]).and_then(track_id)?;
    Some(Track { id, kind, language: if language == "und" { String::new() } else { language }, codec, name })
}

const MAC_LANGUAGES: [(u16, &str); 31] = [
    (1, "fra"), (2, "deu"), (3, "ita"), (4, "nld"), (5, "swe"), (6, "spa"), (7, "dan"), (8, "por"), (9, "nor"), (10, "heb"),
    (11, "jpn"), (12, "ara"), (13, "fin"), (14, "ell"), (17, "tur"), (19, "zho"), (20, "urd"), (21, "hin"), (22, "tha"),
    (23, "kor"), (25, "pol"), (32, "rus"), (33, "zho"), (66, "mar"), (67, "ben"), (69, "guj"), (70, "pan"), (72, "mal"),
    (73, "kan"), (74, "tam"), (75, "tel"),
];

/// The name goes in both places players look: the track's `name`, and the
/// handler's.
fn edit_track(trak: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let named = if name.is_empty() { Vec::new() } else { make(b"name", name.as_bytes()) };
    let more = match find(trak, &[b"udta"]) {
        None if !named.is_empty() => make(b"udta", &named),
        _ => Vec::new(),
    };
    map(
        trak,
        |p, b| match &p.kind {
            b"udta" => {
                let body = map(b, |p, _| Ok((&p.kind == b"name").then(Vec::new)), &named)?;
                Ok(Some(if body.is_empty() { body } else { make(b"udta", &body) }))
            }
            b"mdia" => {
                let hdlr = |p: Part, h: &[u8]| {
                    if &p.kind != b"hdlr" || h.len() < 24 {
                        return Ok(None);
                    }
                    let mut out = h[..24].to_vec();
                    if &h[4..8] == b"mhlr" {
                        let mut end = name.len().min(255);
                        while !name.is_char_boundary(end) {
                            end -= 1;
                        }
                        out.push(end as u8);
                        out.extend(&name.as_bytes()[..end]);
                    } else {
                        out.extend(name.as_bytes());
                        out.push(0);
                    }
                    Ok(Some(make(b"hdlr", &out)))
                };
                Ok(Some(make(b"mdia", &map(b, hdlr, &[])?)))
            }
            _ => Ok(None),
        },
        &more,
    )
}

// ── Tags (iTunes style: udta / meta / ilst) ───────────────────────────────────

const TEXT: u32 = 1;
const NUMBER: u32 = 21;

/// Where a field is stored; the first is written, all are read and replaced.
/// Four characters = an atom, longer = a "----" atom of that name.
fn keys(f: Field) -> &'static [&'static [u8]] {
    match f {
        Field::Title => &[b"\xa9nam"],
        Field::Artists => &[b"\xa9ART"],
        Field::Album => &[b"\xa9alb"],
        Field::Composers => &[b"\xa9wrt"],
        Field::Genres => &[b"\xa9gen", b"gnre"],
        Field::Comment => &[b"\xa9cmt"],
        Field::Description => &[b"ldes", b"desc"],
        Field::Series => &[b"tvsh"],
        Field::Disc => &[b"tvsn"],
        Field::SeriesPart => &[b"tves"],
        Field::Conductor => &[b"DIRECTOR", b"\xa9dir"],
        Field::Narrator => &[b"ACTOR"],
        Field::Publisher => &[b"PUBLISHER", b"\xa9pub"],
        _ => &[],
    }
}

const DATE: &[u8] = b"\xa9day";

/// An `ilst` item: its key and its values, each with its type.
type Item<'a> = (Vec<u8>, Vec<(u32, &'a [u8])>);

fn item(kind: Kind, b: &[u8]) -> Option<Item<'_>> {
    let data = parts(b).ok()?.0.into_iter().filter(|p| &p.kind == b"data").map(|p| &b[p.body..p.end]);
    let values = data.map(|d| Some((u32_at(d, 0)? & 0xff_ffff, d.get(8..)?))).collect::<Option<Vec<_>>>()?;
    let key = match &kind {
        b"----" => find(b, &[b"name"])?.get(4..)?.to_ascii_uppercase(),
        k => k.to_vec(),
    };
    (!values.is_empty()).then_some((key, values))
}

fn new_item(key: &[u8], kind: u32, value: &[u8]) -> Vec<u8> {
    let mut data = kind.to_be_bytes().to_vec();
    data.extend([0; 4]);
    data.extend(value);
    let data = make(b"data", &data);
    match <&Kind>::try_from(key) {
        Ok(k) => make(k, &data),
        Err(_) => {
            let named = |k: &Kind, s: &[u8]| make(k, &[&[0; 4], s].concat());
            make(b"----", &[named(b"mean", b"com.apple.iTunes"), named(b"name", key), data].concat())
        }
    }
}

/// `meta` normally starts with 4 bytes of flags; QuickTime's doesn't.
fn meta_skip(meta: &[u8]) -> usize {
    if meta.get(4..8) == Some(b"hdlr") { 0 } else { 4 }
}

fn is_itunes(meta: &[u8]) -> bool {
    let b = meta.get(meta_skip(meta)..).unwrap_or(&[]);
    find(b, &[b"hdlr"]).is_some_and(|h| h.get(8..12) == Some(b"mdir"))
}

fn ilst(udta: &[u8]) -> Result<Option<&[u8]>, String> {
    let metas = parts(udta)?.0.into_iter().filter(|p| &p.kind == b"meta").map(|p| &udta[p.body..p.end]);
    Ok(metas.filter(|m| is_itunes(m)).find_map(|m| find(&m[meta_skip(m)..], &[b"ilst"])))
}

fn read_tags(udta: &[u8]) -> Result<(Tags, Option<Vec<u8>>), String> {
    let mut items: Vec<(Vec<u8>, String)> = Vec::new();
    let mut cover = None;
    let list = ilst(udta)?.unwrap_or(&[]);
    for p in parts(list)?.0 {
        let Some((key, values)) = item(p.kind, &list[p.body..p.end]) else { continue };
        for (kind, v) in values {
            if key == b"covr" {
                cover = cover.or(Some(v.to_vec()).filter(|v| !v.is_empty()));
                continue;
            }
            let numeric = matches!(kind, 0 | NUMBER) && matches!(&key[..], b"tvsn" | b"tves" | b"gnre");
            let text = if numeric { v.iter().fold(0u64, |n, b| n << 8 | *b as u64).to_string() } else { String::from_utf8_lossy(v).into_owned() };
            items.push((key.clone(), text));
        }
    }
    // QuickTime's older form, straight in `udta`: length, language, text.
    for p in parts(udta)?.0.into_iter().filter(|p| p.kind[0] == 0xa9) {
        let b = &udta[p.body..p.end];
        let n = b.get(..2).map_or(0, |n| u16::from_be_bytes([n[0], n[1]]) as usize);
        if let Some(t) = b.get(4..4 + n) {
            items.push((p.kind.to_vec(), String::from_utf8_lossy(t).into_owned()));
        }
    }
    let all = |k: &[u8]| -> Vec<String> { items.iter().filter(|(key, v)| key == k && !v.is_empty()).map(|(_, v)| v.clone()).collect() };
    let mut tags = Tags::default();
    for f in super::FIELDS {
        let Some(v) = keys(f).iter().filter(|k| **k != b"gnre").map(|k| all(k)).find(|v| !v.is_empty()) else { continue };
        let v = if f.kind() == halo_tags::Kind::List { Ok(halo_tags::Value::List(v)) } else { crate::names::from_text(f, &v[0]) };
        if let Ok(v) = v {
            tags.set(f, v);
        }
    }
    set_date(&mut tags, all(DATE).into_iter().next());
    Ok((tags, cover))
}

fn edit_udta(udta: &[u8], edit: &Edit) -> Result<Vec<u8>, String> {
    let mut gone: Vec<&[u8]> = Vec::new();
    let mut add = Vec::new();
    for f in super::FIELDS {
        let Some(v) = edit.texts(f).filter(|_| !keys(f).is_empty()) else { continue };
        gone.extend(keys(f));
        if v.is_empty() {
            continue;
        }
        let text = v.join("; ");
        match f {
            Field::Disc | Field::SeriesPart => {
                let n: u32 = text.parse().map_err(|_| "The episode number must be a whole number in MP4 and MOV videos.")?;
                add.extend(new_item(keys(f)[0], NUMBER, &n.to_be_bytes()));
            }
            _ => add.extend(new_item(keys(f)[0], TEXT, text.as_bytes())),
        }
        if f == Field::Description {
            // Players that show only the short one get its start.
            let short: String = text.chars().scan(0, |n, c| { *n += c.len_utf8(); (*n <= 255).then_some(c) }).collect();
            add.extend(new_item(b"desc", TEXT, short.as_bytes()));
        }
    }
    let old = {
        let (t, _) = read_tags(udta)?;
        t.original_date.or(t.year.map(|y| format!("{y:04}")))
    };
    if let Some(date) = edit.date(old) {
        gone.push(DATE);
        if let Some(d) = date {
            add.extend(new_item(DATE, TEXT, d.as_bytes()));
        }
    }
    if let Some(c) = edit.cover()? {
        gone.push(b"covr");
        if let Some(c) = c {
            add.extend(new_item(b"covr", if mime(&c).0 == "png" { 14 } else { 13 }, &c));
        }
    }
    let drop = |p: Part, b: &[u8]| Ok(item(p.kind, b).is_some_and(|(k, ..)| gone.contains(&&k[..])).then(Vec::new));
    let list = make(b"ilst", &map(ilst(udta)?.unwrap_or(&[]), drop, &add)?);

    let itunes = parts(udta)?.0.into_iter().any(|p| &p.kind == b"meta" && is_itunes(&udta[p.body..p.end]));
    let more = if itunes {
        Vec::new()
    } else {
        let mut hdlr = vec![0; 8];
        hdlr.extend(b"mdirappl");
        hdlr.extend([0; 9]);
        make(b"meta", &[&[0; 4][..], &make(b"hdlr", &hdlr), &list].concat())
    };
    let mut done = false;
    map(
        udta,
        |p, b| {
            if gone.contains(&&p.kind[..]) {
                return Ok(Some(Vec::new())); // The older form of an edited tag.
            }
            if &p.kind != b"meta" || !is_itunes(b) || done {
                return Ok(None);
            }
            done = true;
            let (flags, rest) = b.split_at(meta_skip(b));
            let has = find(rest, &[b"ilst"]).is_some();
            // The spare room inside goes too: `moov` is rewritten as a whole.
            let inner = |p: Part, _: &[u8]| Ok(match &p.kind {
                b"ilst" => Some(list.clone()),
                b"free" => Some(Vec::new()),
                _ => None,
            });
            Ok(Some(make(b"meta", &[flags, &map(rest, inner, if has { &[] } else { &list })?].concat())))
        },
        &more,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_values_of_one_tag_are_all_read() {
        let two = |a: &[u8], b: &[u8]| {
            let data = |v: &[u8]| make(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], v].concat());
            make(b"\xa9ART", &[data(a), data(b)].concat())
        };
        let list = [new_item(b"\xa9gen", TEXT, b"Drama"), new_item(b"\xa9gen", TEXT, b"Family"), two(b"One", b"Two")].concat();
        let hdlr = make(b"hdlr", &[&[0; 8][..], b"mdirappl", &[0; 9]].concat());
        let udta = make(b"meta", &[&[0; 4][..], &hdlr, &make(b"ilst", &list)].concat());
        let (tags, _) = read_tags(&udta).unwrap();
        assert_eq!((tags.genres, tags.artists), (vec!["Drama".into(), "Family".into()], vec!["One".into(), "Two".into()]));
    }
}
