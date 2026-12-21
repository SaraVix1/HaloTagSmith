//! Names inside tag values: splitting "A, B" into names, renaming one name
//! without touching its neighbours, and finding other spellings of a name.

use std::collections::BTreeSet;

use halo_tags::{Field, Kind, Tags, Value};

/// What separates names inside one value. Halo's default (`scan.delimiters`),
/// so both apps see the same artists, composers and genres.
pub const DELIMITERS: [char; 5] = [',', ';', '|', ':', '&'];

/// The names in `values`, in order, without repeats.
pub fn split(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in values.iter().flat_map(|v| v.split(DELIMITERS)).map(str::trim) {
        if !name.is_empty() && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// What a file can be filtered by in `field`: each name of a list field, else
/// the whole value. Empty = the field isn't filled in.
pub fn of(tags: &Tags, field: Field) -> Vec<String> {
    match tags.get(field) {
        Value::List(l) => split(&l),
        Value::Text(t) => t.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).into_iter().collect(),
        Value::Number(n) => n.map(|n| n.to_string()).into_iter().collect(),
        Value::Pictures(_) => Vec::new(),
    }
}

/// `tags`' value of `field` with every name in `from` replaced by `to`; `None`
/// if it holds none of them (or `to` doesn't fit the field). The other names
/// and the separators around them stay as they are.
pub fn rename(tags: &Tags, field: Field, from: &BTreeSet<String>, to: &str) -> Option<Value> {
    let to = to.trim();
    if to.is_empty() {
        return None;
    }
    let new = match tags.get(field) {
        Value::List(items) => {
            let mut seen = false;
            let items = items.iter().filter_map(|i| rename_item(i, from, to, &mut seen)).collect();
            Value::List(items)
        }
        Value::Text(Some(t)) if from.contains(t.trim()) => Value::Text(Some(to.to_string())),
        Value::Number(Some(n)) if from.contains(&n.to_string()) => Value::Number(Some(to.parse().ok()?)),
        _ => return None,
    };
    (new != tags.get(field)).then_some(new)
}

/// One list item with its names replaced. `seen` is whether `to` was already
/// used in this file, so merging "Raja" and "Ilaiyaraaja" leaves one name.
fn rename_item(item: &str, from: &BTreeSet<String>, to: &str, seen: &mut bool) -> Option<String> {
    let mut out = String::new();
    let mut rest = item;
    let mut sep = String::new();
    let mut kept = 0;
    loop {
        let end = rest.find(DELIMITERS);
        let part = &rest[..end.unwrap_or(rest.len())];
        let name = part.trim();
        let hit = from.contains(name) || name == to;
        if !(hit && *seen) {
            if kept > 0 {
                out.push_str(&sep);
            }
            match hit {
                true => {
                    *seen = true;
                    // Keep the spacing around the name.
                    let lead = &part[..part.len() - part.trim_start().len()];
                    let trail = &part[part.trim_end().len()..];
                    out.push_str(lead);
                    out.push_str(to);
                    out.push_str(trail);
                }
                false => out.push_str(part),
            }
            kept += 1;
        }
        let Some(e) = end else { break };
        let d = rest[e..].chars().next()?;
        sep = d.to_string();
        rest = &rest[e + d.len_utf8()..];
    }
    let out = out.trim().to_string();
    (!out.is_empty()).then_some(out)
}

/// A name without case, accents, dots and spaces: "A. R. Rahman" = "AR Rahman".
pub fn key(name: &str) -> String {
    const FOLD: [(&str, char); 7] = [
        ("àáâãäåāăą", 'a'),
        ("çćč", 'c'),
        ("èéêëēėęě", 'e'),
        ("ìíîïīį", 'i'),
        ("ñńň", 'n'),
        ("òóôõöøō", 'o'),
        ("ùúûüūů", 'u'),
    ];
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| FOLD.iter().find(|(set, _)| set.contains(c)).map_or(c, |(_, to)| *to))
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Are these two spellings of one name? Same [`key`], or the same words in
/// another order ("Rahman, A.R."), or a letter or two apart in a long name.
/// Only a suggestion: the user sees the names before anything changes.
pub fn alike(a: &str, b: &str) -> bool {
    let (ka, kb) = (key(a), key(b));
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    if ka == kb || words(a) == words(b) {
        return true;
    }
    // "Vol 1" and "Vol 2", or "1998" and "1999", are different things.
    let digits = |s: &str| s.chars().filter(|c| c.is_numeric()).collect::<String>();
    if digits(&ka) != digits(&kb) {
        return false;
    }
    let (ca, cb): (Vec<char>, Vec<char>) = (ka.chars().collect(), kb.chars().collect());
    let allowed = match ca.len().min(cb.len()) {
        0..=5 => 0,
        6..=9 => 1,
        _ => 2,
    };
    ca.len().abs_diff(cb.len()) <= allowed && distance(&ca, &cb) <= allowed
}

fn words(s: &str) -> Vec<String> {
    let mut w: Vec<String> = s.split(|c: char| !c.is_alphanumeric()).map(key).filter(|w| !w.is_empty()).collect();
    w.sort();
    w
}

/// Levenshtein distance.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The text shown for a value in a form: list items joined with "; ".
pub fn to_text(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone().unwrap_or_default(),
        Value::Number(n) => n.map(|n| n.to_string()).unwrap_or_default(),
        Value::List(l) => l.join("; "),
        Value::Pictures(_) => String::new(),
    }
}

/// The value typed into a form (empty clears the field). Only ";" separates
/// list items, so "Earth, Wind & Fire" can be typed as one artist.
pub fn from_text(field: Field, s: &str) -> Result<Value, String> {
    let s = s.trim();
    Ok(match field.kind() {
        Kind::Text => Value::Text((!s.is_empty()).then(|| s.to_string())),
        Kind::List => {
            Value::List(s.split(';').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect())
        }
        Kind::Number if s.is_empty() => Value::Number(None),
        Kind::Number => {
            Value::Number(Some(s.parse().map_err(|_| format!("{} must be a whole number", field.label()))?))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composers(items: &[&str]) -> Tags {
        Tags { composers: items.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    fn renamed(items: &[&str], from: &[&str], to: &str) -> Option<Vec<String>> {
        let from = from.iter().map(|s| s.to_string()).collect();
        rename(&composers(items), Field::Composers, &from, to).map(|v| match v {
            Value::List(l) => l,
            _ => panic!(),
        })
    }

    #[test]
    fn splits_like_halo() {
        assert_eq!(split(&["A, B & C".into(), "B".into(), " ; ".into()]), ["A", "B", "C"]);
    }

    #[test]
    fn rename_leaves_the_neighbours_alone() {
        assert_eq!(renamed(&["Deva, Raja & Vidyasagar"], &["Raja"], "Ilaiyaraaja").unwrap(), ["Deva, Ilaiyaraaja & Vidyasagar"]);
        assert_eq!(renamed(&["Deva", "Raja"], &["Raja"], "Ilaiyaraaja").unwrap(), ["Deva", "Ilaiyaraaja"]);
        assert_eq!(renamed(&["Rajan"], &["Raja"], "Ilaiyaraaja"), None);
        assert_eq!(renamed(&["Raja"], &["Raja"], " "), None);
    }

    #[test]
    fn merging_spellings_leaves_one() {
        assert_eq!(renamed(&["Raja, Deva; Ilayaraja"], &["Raja", "Ilayaraja"], "Ilaiyaraaja").unwrap(), ["Ilaiyaraaja, Deva"]);
        assert_eq!(renamed(&["Raja", "Ilaiyaraaja"], &["Raja"], "Ilaiyaraaja").unwrap(), ["Ilaiyaraaja"]);
        assert_eq!(renamed(&["Raja, Deva", "Raja"], &["Raja"], "X").unwrap(), ["X, Deva"]);
    }

    #[test]
    fn rename_text_and_number() {
        let t = Tags { album: Some("Roja ".into()), year: Some(1992), ..Default::default() };
        let one = |s: &str| BTreeSet::from([s.to_string()]);
        assert_eq!(rename(&t, Field::Album, &one("Roja"), "Roja (OST)"), Some(Value::Text(Some("Roja (OST)".into()))));
        assert_eq!(rename(&t, Field::Year, &one("1992"), "1993"), Some(Value::Number(Some(1993))));
        assert_eq!(rename(&t, Field::Year, &one("1992"), "soon"), None);
    }

    #[test]
    fn finds_other_spellings() {
        assert!(alike("A. R. Rahman", "AR Rahman"));
        assert!(alike("Rahman A.R.", "A.R. Rahman"));
        assert!(alike("Ilaiyaraaja", "Ilayaraaja"));
        assert!(alike("Beyoncé", "Beyonce"));
        assert!(!alike("Deva", "Devi"));
        assert!(!alike("Greatest Hits Vol 1", "Greatest Hits Vol 2"));
        assert!(!alike("Harris Jayaraj", "Vidyasagar"));
    }

    #[test]
    fn form_text_round_trips() {
        let v = from_text(Field::Artists, "Earth, Wind & Fire; Deva;").unwrap();
        assert_eq!(v, Value::List(vec!["Earth, Wind & Fire".into(), "Deva".into()]));
        assert_eq!(to_text(&v), "Earth, Wind & Fire; Deva");
        assert_eq!(from_text(Field::Year, " ").unwrap(), Value::Number(None));
        assert!(from_text(Field::Year, "19x").is_err());
    }
}
