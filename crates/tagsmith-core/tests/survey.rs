//! Which files of a real library Tagsmith can't read or save. Only reads the
//! library: each save is tried on a small copy (the tag, the start of the
//! sound and the file's end), which is deleted after.
//!
//! `TAGSMITH_SURVEY=/music:/more cargo test -p tagsmith-core --test survey -- --ignored --nocapture`

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use tagsmith_core::edit::{self, Change, Saving};
use tagsmith_core::folder::{scan, Progress};
use tagsmith_core::video;
use tagsmith_core::{Field, Value};

/// The start of the file to keep: room for a large tag and some sound.
const HEAD: u64 = 24 * 1024 * 1024;
const TAIL: u64 = 64 * 1024;

/// A copy that a save treats as the file: its start and its end.
fn small_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut f = File::open(from)?;
    let len = f.metadata()?.len();
    let mut out = File::create(to)?;
    if len <= HEAD + TAIL {
        std::io::copy(&mut f, &mut out)?;
        return Ok(());
    }
    std::io::copy(&mut (&mut f).take(HEAD), &mut out)?;
    f.seek(SeekFrom::Start(len - TAIL))?;
    std::io::copy(&mut f, &mut out)?;
    out.flush()
}

#[test]
#[ignore]
fn survey() {
    let roots = std::env::var("TAGSMITH_SURVEY").expect("TAGSMITH_SURVEY=dir:dir");
    let work = tempfile::tempdir().unwrap();
    let saving = Saving::within(&work.path().join(".keep"));
    let mut why: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut seen = std::collections::HashSet::new();
    let mut count = 0;
    for root in roots.split(':') {
        let entries = scan(Path::new(root), &[], &Progress::default()).unwrap();
        for e in entries {
            if !seen.insert(e.path.clone()) {
                continue;
            }
            count += 1;
            if count % 200 == 0 {
                eprintln!("… {count}");
            }
            if let Some(err) = &e.error {
                why.entry(format!("read: {err}")).or_default().push(e.path.clone());
                continue;
            }
            let copy = work.path().join(format!("c.{}", e.path.extension().unwrap().to_string_lossy()));
            let made = match video::is_video(&e.path) {
                true => std::fs::copy(&e.path, &copy).map(|_| ()),
                false => small_copy(&e.path, &copy),
            };
            if let Err(err) = made {
                why.entry(format!("copy: {err}")).or_default().push(e.path.clone());
                continue;
            }
            let c = Change { path: copy.clone(), fields: vec![(Field::Comment, Value::Text(Some("Tagsmith check".into())))], ..Default::default() };
            let out = edit::apply(&[c], &saving, &Progress::default());
            if let Some((_, err)) = out.failed.first() {
                why.entry(format!("save: {err}")).or_default().push(e.path.clone());
            }
            let _ = std::fs::remove_file(&copy);
        }
    }
    println!("\n{count} files, {} with a problem", why.values().map(Vec::len).sum::<usize>());
    for (w, files) in &why {
        println!("\n{} × {w}", files.len());
        for f in files.iter().take(5) {
            println!("    {}", f.display());
        }
    }
}
