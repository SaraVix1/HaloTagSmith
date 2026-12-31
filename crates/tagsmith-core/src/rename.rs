//! Renaming the files of a book by one pattern: "Ponniyin Selvan ###" makes
//! "Ponniyin Selvan 007.mp3" of the file with number 7.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use halo_tags::{Field, Value};

use crate::edit::Change;
use crate::folder::Entry;
use crate::storage;

/// Each file's number, from its name. Names often hold other numbers too
/// ("KI PI 2500 Ep 624"): the one that differs most from file to file is it.
pub fn numbers(files: &[PathBuf]) -> Vec<Option<u32>> {
    let runs: Vec<Vec<(usize, usize)>> = files.iter().map(|f| digits(&stem(f))).collect();
    let pick = chosen(files, &runs);
    let number = |(f, r): (&PathBuf, &Vec<(usize, usize)>)| {
        let (a, b) = *at(r, pick)?;
        stem(f)[a..b].parse().ok()
    };
    files.iter().zip(&runs).map(number).collect()
}

/// A pattern to start from: what most names have before their number.
pub fn suggest(files: &[PathBuf], book: Option<&str>) -> String {
    let runs: Vec<Vec<(usize, usize)>> = files.iter().map(|f| digits(&stem(f))).collect();
    let pick = chosen(files, &runs);
    let mut count: HashMap<String, usize> = HashMap::new();
    for (f, r) in files.iter().zip(&runs) {
        if let Some((a, _)) = at(r, pick) {
            *count.entry(stem(f)[..*a].replace('#', "")).or_default() += 1;
        }
    }
    let common = count.into_iter().filter(|(p, _)| p.chars().any(char::is_alphabetic));
    let common = common.max_by_key(|(p, n)| (*n, std::cmp::Reverse(p.clone()))).map(|(p, _)| p);
    let clean = |b: &str| b.replace(|c: char| FORBIDDEN.contains(&c) || c == '#', " ").trim().to_string();
    let start = common.or_else(|| book.map(|b| format!("{} ", clean(b))).filter(|b| b.len() > 1)).unwrap_or("Chapter ".into());
    let most = numbers(files).into_iter().flatten().max().unwrap_or(0).max(files.len() as u32);
    format!("{start}{}", "#".repeat(most.to_string().len().max(2)))
}

/// A digit run by place, counted from the start or from the end.
#[derive(Debug, Clone, Copy)]
enum Pick {
    Start(usize),
    End(usize),
}

fn at(runs: &[(usize, usize)], p: Pick) -> Option<&(usize, usize)> {
    match p {
        Pick::Start(i) => runs.get(i),
        Pick::End(i) => runs.len().checked_sub(i + 1).and_then(|i| runs.get(i)),
    }
}

fn chosen(files: &[PathBuf], runs: &[Vec<(usize, usize)>]) -> Pick {
    let most = runs.iter().map(Vec::len).max().unwrap_or(0);
    let mut best = ((0, 0), Pick::End(0));
    for p in (0..most).flat_map(|i| [Pick::End(i), Pick::Start(i)]) {
        let mut values: HashSet<u32> = HashSet::new();
        let mut before: HashMap<String, usize> = HashMap::new();
        for (f, r) in files.iter().zip(runs) {
            let Some((a, b)) = at(r, p) else { continue };
            let name = stem(f);
            values.extend(name[*a..*b].parse::<u32>().ok());
            let gap = name[..*a].rsplit(|c: char| c.is_ascii_digit()).next().unwrap_or("");
            let word = gap.rsplit(|c: char| !c.is_alphabetic()).find(|w| !w.is_empty()).unwrap_or("").to_lowercase();
            *before.entry(word).or_default() += 1;
        }
        // Of equals, the one that follows the same word most often.
        let score = (values.len(), before.into_values().max().unwrap_or(0));
        if score > best.0 {
            best = (score, p);
        }
    }
    best.1
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn digits(s: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, _) in s.bytes().enumerate().filter(|(_, b)| b.is_ascii_digit()) {
        match out.last_mut() {
            Some((_, end)) if *end == i => *end = i + 1,
            _ => out.push((i, i + 1)),
        }
    }
    out
}

/// Not allowed in file names on Windows (and `/` nowhere): the files may well
/// be copied to such a disk.
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// `file` under another name (given without extension), if it can have that.
pub fn to(file: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A file needs a name.".into());
    }
    allowed(name)?;
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let to = file.with_file_name(format!("{name}{ext}"));
    if to.file_name().is_some_and(|n| n.len() > 250) {
        return Err("This file name is too long.".into());
    }
    let only_case = to.to_string_lossy().to_lowercase() == file.to_string_lossy().to_lowercase();
    if !only_case && storage::exists(&to) {
        return Err("Another file has this name.".into());
    }
    Ok(to)
}

/// Subtitles beside a video that players find by its name ("Movie.en.srt"),
/// with their names once the video is called `to`. "Movie.Part2.srt" isn't
/// Movie's when there is a "Movie.Part2.mkv".
pub(crate) fn subtitles(video: &Path, to: &Path) -> Vec<(PathBuf, PathBuf)> {
    let (old, new) = (stem(video), stem(to));
    let beside = video.parent().and_then(|d| storage::of(d).list(d).ok()).unwrap_or_default();
    let beside: Vec<PathBuf> = beside.into_iter().map(|f| f.path).collect();
    let others: Vec<String> =
        beside.iter().filter(|p| crate::video::is_video(p)).map(|p| format!("{}.", stem(p))).filter(|s| s.len() > old.len() + 1).collect();
    let files = beside.iter().filter_map(|f| {
        let name = f.file_name()?.to_str()?;
        if others.iter().any(|o| name.starts_with(o)) {
            return None;
        }
        let rest = name.strip_prefix(&old)?.strip_prefix('.')?;
        let ext = rest.rsplit('.').next()?.to_lowercase();
        let ours = ["srt", "ass", "ssa", "sub", "idx", "vtt", "sup"].contains(&ext.as_str());
        ours.then(|| (f.clone(), to.with_file_name(format!("{new}.{rest}"))))
    });
    files.collect()
}

/// `name` without what file names can't contain: "Kabali: 2" → "Kabali - 2".
pub fn clean(name: &str) -> String {
    let name = name.replace(": ", " - ");
    let name: String = name.chars().map(|c| if FORBIDDEN.contains(&c) || c.is_control() { ' ' } else { c }).collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ").trim_start_matches('.').to_string()
}

fn allowed(name: &str) -> Result<(), String> {
    if let Some(c) = name.chars().find(|c| FORBIDDEN.contains(c) || c.is_control()) {
        return Err(format!("File names can't contain {c}"));
    }
    if name.trim().starts_with('.') {
        return Err("A name starting with a dot would hide the files.".into());
    }
    Ok(())
}

/// Why the pattern can't be used, if it can't.
pub fn check(pattern: &str) -> Result<(), String> {
    allowed(pattern)?;
    match pattern.split(|c| c != '#').filter(|r| !r.is_empty()).count() {
        0 => Err("Put # where the number goes, for example: Chapter ###".into()),
        1 => Ok(()),
        _ => Err("Put # in one place only.".into()),
    }
}

/// The name (without extension) of number `n`; also its chapter title.
pub fn name(pattern: &str, n: u32) -> String {
    let width = pattern.matches('#').count();
    let run = "#".repeat(width);
    pattern.replacen(&run, &format!("{n:0width$}"), 1).trim().to_string()
}

/// New paths for `files` (a valid pattern given), or why one can't have its.
pub fn plan(files: &[(PathBuf, Option<u32>)], pattern: &str) -> Vec<Result<PathBuf, String>> {
    let to: Vec<Option<PathBuf>> = files
        .iter()
        .map(|(f, n)| {
            let ext = f.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            Some(f.with_file_name(format!("{}{ext}", name(pattern, (*n)?))))
        })
        .collect();
    // Names differing only in case are the same file on many disks.
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let mut count: HashMap<String, usize> = HashMap::new();
    for t in to.iter().flatten() {
        *count.entry(lower(t)).or_default() += 1;
    }
    let ours: HashSet<String> = files.iter().map(|(f, _)| lower(f)).collect();
    let judge = |t: Option<PathBuf>| {
        let t = t.ok_or("No number")?;
        if count[&lower(&t)] > 1 {
            return Err("Number used twice".to_string());
        }
        if t.file_name().is_some_and(|n| n.len() > 250) {
            return Err("Name too long".into());
        }
        if !ours.contains(&lower(&t)) && storage::exists(&t) {
            return Err("Another file has this name".into());
        }
        Ok(t)
    };
    to.into_iter().map(judge).collect()
}

/// A renaming being prepared: numbers and pattern can be changed until every
/// file has a name of its own.
#[derive(Debug, Clone, Default)]
pub struct Renaming {
    /// With the number as typed.
    pub files: Vec<(PathBuf, String)>,
    pub pattern: String,
    /// Each file's new path; empty while the pattern is wrong.
    pub to: Vec<Result<PathBuf, String>>,
    pub error: Option<String>,
    /// How many different books the files are from.
    pub books: usize,
}

impl Renaming {
    /// `None` without files.
    pub fn new(entries: &[&Entry]) -> Option<Renaming> {
        let album = entries.first()?.tags.album.clone();
        let books = entries.iter().map(|e| e.album_key()).collect::<HashSet<_>>().len();
        let paths: Vec<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
        let numbers = numbers(&paths);
        let pattern = suggest(&paths, album.as_deref());
        let mut files: Vec<_> = paths.into_iter().zip(numbers).collect();
        // In the order of the numbers; those without one first, to be
        // noticed.
        files.sort_by(|(a, m), (b, n)| (m, a).cmp(&(n, b)));
        let files = files.into_iter().map(|(p, n)| (p, n.map(|n| n.to_string()).unwrap_or_default())).collect();
        let mut r = Renaming { files, pattern, books, ..Default::default() };
        r.work_out();
        Some(r)
    }

    pub fn set_pattern(&mut self, p: String) {
        self.pattern = p;
        self.work_out();
    }

    pub fn set_number(&mut self, i: usize, n: String) {
        if let Some(f) = self.files.get_mut(i) {
            f.1 = n;
        }
        self.work_out();
    }

    /// Leave a file as it is.
    pub fn skip(&mut self, i: usize) {
        if i < self.files.len() {
            self.files.remove(i);
            self.work_out();
        }
    }

    fn numbered(&self) -> Vec<(PathBuf, Option<u32>)> {
        // Chapter numbers have 16 bits in most tag formats.
        self.files.iter().map(|(p, n)| (p.clone(), n.trim().parse::<u16>().ok().map(u32::from))).collect()
    }

    fn work_out(&mut self) {
        self.error = check(&self.pattern).err();
        self.to = match self.error {
            None => plan(&self.numbered(), &self.pattern),
            Some(_) => Vec::new(),
        };
    }

    pub fn problems(&self) -> usize {
        self.to.iter().filter(|t| t.is_err()).count()
    }

    pub fn ready(&self) -> bool {
        self.error.is_none() && !self.files.is_empty() && self.problems() == 0
    }

    pub fn changes(&self) -> Vec<Change> {
        let files = self.numbered().into_iter().zip(&self.to);
        files
            .filter_map(|((path, n), to)| {
                let (n, to) = (n?, to.as_ref().ok()?.clone());
                let title = Value::Text(Some(name(&self.pattern, n)));
                let fields = vec![(Field::Title, title), (Field::Track, Value::Number(Some(n)))];
                Some(Change { path, fields, rename: Some(to), ..Default::default() })
            })
            .collect()
    }
}

/// Rename files, never onto an existing one. A file whose new name is another
/// one's old name waits for it; a ring of them goes through a spare name.
/// Returns the failed ones, which keep their names.
pub(crate) fn move_all(list: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, String)> {
    let mut failed = Vec::new();
    let from: HashMap<&Path, usize> = list.iter().enumerate().map(|(i, (f, _))| (f.as_path(), i)).collect();
    let waits: HashMap<&Path, usize> = list.iter().enumerate().map(|(i, (_, t))| (t.as_path(), i)).collect();
    let mut done = vec![false; list.len()];
    // Follow the chain of names each rename frees.
    let mut run = |start: usize, done: &mut Vec<bool>| {
        let mut next = Some(start);
        while let Some(i) = next.filter(|i| !done[*i]) {
            done[i] = true;
            let (f, t) = &list[i];
            if let Err(e) = move_one(f, f, t) {
                failed.push((f.clone(), e));
                return;
            }
            next = waits.get(f.as_path()).copied();
        }
    };
    for (i, (_, t)) in list.iter().enumerate() {
        if !from.contains_key(t.as_path()) {
            run(i, &mut done);
        }
    }
    // Left: rings, and what waits for a file that failed.
    for i in 0..list.len() {
        if done[i] {
            continue;
        }
        let (f, t) = &list[i];
        let mut ring = vec![i];
        while let Some(n) = waits.get(list[ring[ring.len() - 1]].0.as_path()).filter(|n| !done[**n] && !ring.contains(n)) {
            ring.push(*n);
        }
        if waits.get(list[ring[ring.len() - 1]].0.as_path()) != Some(&i) {
            continue; // Handled by the pass below.
        }
        let spare = f.with_file_name(format!(".tagsmith-{}-{i}", std::process::id()));
        done[i] = true;
        if let Err(e) = move_one(f, f, &spare) {
            failed.push((f.clone(), e));
            continue;
        }
        for n in &ring[1..] {
            done[*n] = true;
            let (f, t) = &list[*n];
            if let Err(e) = move_one(f, f, t) {
                failed.push((f.clone(), e));
                break;
            }
        }
        if let Err(e) = move_one(&spare, f, t) {
            // Back to its own name, if that is still free.
            let e = move_one(&spare, f, f).err().map_or(e, |b| format!("{b} It is now called {}.", spare.display()));
            failed.push((f.clone(), e));
        }
    }
    for (i, (f, t)) in list.iter().enumerate().filter(|(i, _)| !done[*i]) {
        let _ = i;
        failed.push((f.clone(), format!("{} is still in use by another file.", t.file_name().unwrap_or_default().to_string_lossy())));
    }
    failed
}

/// `own` is the file's name in the list, to allow changing only its case.
fn move_one(from: &Path, own: &Path, to: &Path) -> Result<(), String> {
    let only_case = own != to && own.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
    if !only_case && storage::exists(to) {
        return Err(format!("There is already a file called {}.", to.file_name().unwrap_or_default().to_string_lossy()));
    }
    storage::of(from).rename(from, to).map_err(|e| format!("Can't rename: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn subtitles_go_with_their_video() {
        let d = tempfile::tempdir().unwrap();
        for n in ["Don.mkv", "Don.srt", "Don.en.srt", "Don 2.srt", "Don.txt"] {
            std::fs::write(d.path().join(n), n).unwrap();
        }
        let mut l = subtitles(&d.path().join("Don.mkv"), &d.path().join("New.mkv"));
        l.sort();
        let names: Vec<_> = l.iter().map(|(f, t)| (f.file_name().unwrap().to_str().unwrap(), t.file_name().unwrap().to_str().unwrap())).collect();
        assert_eq!(names, [("Don.en.srt", "New.en.srt"), ("Don.srt", "New.srt")]);
        assert_eq!(clean("Kabali: 2/3?"), "Kabali - 2 3");
        assert!(to(&d.path().join("Don.mkv"), "Don").is_ok() && to(&d.path().join("Don.mkv"), " ").is_err());
    }

    #[test]
    fn finds_the_number_that_changes() {
        let n = |l: &[&str]| numbers(&paths(l));
        assert_eq!(n(&["KI PI 2500 Ep 624.mp3", "KI PI 2500 Ep 7.mp3", "KI PI 2500 - Ep 0625 (128k).mp3"]), [Some(624), Some(7), Some(625)]);
        assert_eq!(n(&["01 - Book 3.mp3", "02 - Book 3.mp3", "03 - Book 3.mp3"]), [Some(1), Some(2), Some(3)]);
        assert_eq!(n(&["Ep 1 2024.mp3", "Ep 2 2024.mp3", "Intro.mp3"]), [Some(1), Some(2), None]);
        assert_eq!(n(&["Only 12.mp3"]), [Some(12)]);
        assert_eq!(suggest(&paths(&["KI PI 2500 Ep 624.mp3", "KI PI 2500 Ep 7.mp3"]), None), "KI PI 2500 Ep ###");
        assert_eq!(suggest(&paths(&["1.mp3", "2.mp3"]), Some("Dune: One")), "Dune  One ##");
        assert_eq!(suggest(&paths(&["1.mp3"]), None), "Chapter ##");
    }

    #[test]
    fn patterns_and_plans() {
        assert_eq!(name("Ep ### end", 7), "Ep 007 end");
        assert_eq!(name("Ep ##", 1234), "Ep 1234");
        for bad in ["Ep", "a/#", "# of #", ".#"] {
            assert!(check(bad).is_err(), "{bad}");
        }
        let dir = tempfile::tempdir().unwrap();
        let f = |n: &str| dir.path().join(n);
        std::fs::write(f("E 4.mp3"), "").unwrap();
        let files = [("a.mp3", Some(1)), ("b.mp3", Some(2)), ("c.mp3", Some(2)), ("d.mp3", None), ("e.mp3", Some(4))];
        let got = plan(&files.map(|(n, x)| (f(n), x)), "E #");
        assert_eq!(got[0], Ok(f("E 1.mp3")));
        assert!(got[1..].iter().all(Result::is_err), "{got:?}");
    }

    #[test]
    fn names_are_passed_on_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let f = |n: &str| dir.path().join(n);
        let fill = |l: &[&str]| l.iter().for_each(|n| std::fs::write(f(n), n).unwrap());
        let read = |n: &str| std::fs::read_to_string(f(n)).unwrap_or_default();
        let go = |l: &[(&str, &str)]| move_all(&l.iter().map(|(a, b)| (f(a), f(b))).collect::<Vec<_>>());
        fill(&["1", "2", "3", "x", "y", "z", "p", "q", "taken"]);
        // A chain, a ring, and a blocked one with a file waiting for it.
        let failed = go(&[("1", "2"), ("2", "3"), ("3", "4"), ("x", "y"), ("y", "z"), ("z", "x"), ("p", "taken"), ("q", "p")]);
        assert_eq!([read("2"), read("3"), read("4")], ["1", "2", "3"]);
        assert_eq!([read("y"), read("z"), read("x")], ["x", "y", "z"]);
        assert_eq!([read("p"), read("q"), read("taken")], ["p", "q", "taken"]);
        let mut failed: Vec<_> = failed.into_iter().map(|(p, _)| p).collect();
        failed.sort();
        assert_eq!(failed, [f("p"), f("q")]);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 9);
    }
}
