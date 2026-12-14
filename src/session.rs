use crate::{allowed, Url, HOME};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub const LIMIT: usize = 8;

pub fn document(url: &Url) -> Option<String> {
    if !allowed(url) {
        return None;
    }
    let mut parts = url.path_segments()?;
    let kind = parts.next()?;
    let key = parts.next()?;
    if !matches!(kind, "design" | "file" | "board" | "slides" | "proto")
        || !(1..=128).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some(format!("https://www.figma.com/{kind}/{key}"))
}

// Legacy /file links share an editor with /design, but a presentation
// and its source design must be able to coexist.
pub fn identity(url: &Url) -> Option<String> {
    document(url).map(|s| s.replacen("/file/", "/design/", 1))
}

pub fn parse(data: &str) -> Vec<(Url, bool)> {
    let mut seen = std::collections::HashSet::new();
    data.lines()
        .filter_map(|line| {
            let pinned = line.starts_with("* ");
            let line = line.strip_prefix("* ").unwrap_or(line);
            let url = Url::parse(line).ok()?;
            if line == HOME || document(&url).as_deref() == Some(line) {
                Some((url, pinned))
            } else {
                None
            }
        })
        .filter(|(url, _)| match identity(url) {
            Some(id) => seen.insert(id),
            None => true,
        })
        .take(LIMIT)
        .collect()
}

pub fn save(path: &Path, contents: &str) -> io::Result<()> {
    if fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(());
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    out.write_all(contents.as_bytes())?;
    drop(out);
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_ignores_node_and_title_but_preserves_presentation() {
        let url = |path: &str| Url::parse(&format!("https://www.figma.com/{path}")).unwrap();
        let key = identity(&url("design/Key/name?node-id=1-2"));
        assert_eq!(key, identity(&url("file/Key")));
        assert_ne!(key, identity(&url("proto/Key")));
        assert_ne!(key, identity(&url("design/key")));
        assert_eq!(identity(&url("files/")), None);
        let list = format!("{}\n{}\n{HOME}\n{HOME}", url("file/Key"), url("design/Key"));
        assert_eq!(parse(&list).len(), 3);
    }
    #[test]
    fn strips_titles_queries_and_fragments() {
        assert_eq!(
            document(
                &Url::parse("https://figma.com/design/Ab3-X_Y/secret?token=secret#private")
                    .unwrap()
            )
            .unwrap(),
            "https://www.figma.com/design/Ab3-X_Y"
        );
    }
    #[test]
    fn restore_revalidates_input() {
        let data="https://www.figma.com/login/token\nhttps://evil.test/design/key\nhttps://www.figma.com/design/a%2Fb\nhttps://www.figma.com/file/key?t=secret\nhttps://www.figma.com/board/key";
        assert!(parse(&format!("* {HOME}"))[0].1);
        assert_eq!(parse(data).len(), 1);
        assert_eq!(parse(data)[0].0.path(), "/board/key");
        assert_eq!(parse(&format!("{HOME}\n").repeat(40)).len(), LIMIT);
    }
}
