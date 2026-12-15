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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Frame {
    fn parse(header: &str) -> Option<Self> {
        let mut fields = header.strip_prefix("# window ")?.split_whitespace();
        let mut number = || fields.next()?.parse::<i32>().ok();
        let (x, y, width, height) = (number()?, number()?, number()?, number()?);
        if fields.next().is_some()
            || !(1..=65536).contains(&width)
            || !(1..=65536).contains(&height)
        {
            return None;
        }
        Some(Self {
            x,
            y,
            width: width.max(720),
            height: height.max(480),
        })
    }

    // Keep a draggable stretch of the top edge and some content on one screen.
    pub fn visible_on(self, screen: Self) -> bool {
        let right = self
            .x
            .saturating_add(self.width)
            .min(screen.x.saturating_add(screen.width));
        right.saturating_sub(self.x.max(screen.x)) >= 160
            && self.y >= screen.y
            && screen
                .y
                .saturating_add(screen.height)
                .saturating_sub(self.y)
                >= 100
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Window {
    pub frame: Option<Frame>,
    pub tabs: Vec<(Url, bool)>,
}

pub fn encode(windows: &[Window]) -> String {
    let mut lines = Vec::new();
    for window in windows {
        if window.tabs.is_empty() {
            continue;
        }
        if let Some(Frame {
            x,
            y,
            width,
            height,
        }) = window.frame
        {
            lines.push(format!("# window {x} {y} {width} {height}"));
        }
        for (url, pinned) in &window.tabs {
            let prefix = if *pinned { "* " } else { "" };
            lines.push(prefix.to_owned() + &document(url).unwrap_or_else(|| HOME.into()));
        }
    }
    lines.join("\n")
}

pub fn parse(data: &str) -> Vec<Window> {
    let mut seen = std::collections::HashSet::new();
    let mut windows = Vec::new();
    let mut current = Window::default();
    let mut valid = true;
    let mut count = 0;
    for line in data.lines() {
        if line.starts_with('#') {
            if !current.tabs.is_empty() {
                windows.push(std::mem::take(&mut current));
            }
            current.frame = Frame::parse(line);
            valid = current.frame.is_some();
            continue;
        }
        if !valid {
            continue;
        }
        let pinned = line.starts_with("* ");
        let line = line.strip_prefix("* ").unwrap_or(line);
        let Ok(url) = Url::parse(line) else { continue };
        if line != HOME && document(&url).as_deref() != Some(line) {
            continue;
        }
        if identity(&url).is_some_and(|id| !seen.insert(id)) {
            continue;
        }
        current.tabs.push((url, pinned));
        count += 1;
        if count == LIMIT {
            break;
        }
    }
    if !current.tabs.is_empty() {
        windows.push(current);
    }
    windows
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
        assert_eq!(parse(&list)[0].tabs.len(), 3);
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
        assert!(parse(&format!("* {HOME}"))[0].tabs[0].1);
        assert_eq!(parse(data).len(), 1);
        assert_eq!(parse(data)[0].tabs[0].0.path(), "/board/key");
        assert_eq!(parse(&format!("{HOME}\n").repeat(40))[0].tabs.len(), LIMIT);
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn round_trip_windows_and_legacy_session() {
        let old = format!("{HOME}\n* https://www.figma.com/design/A");
        let legacy = parse(&old);
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].frame, None);
        assert_eq!(legacy[0].tabs.len(), 2);
        let text = format!("# window -1200 20 980 640\n{old}\n# window 40 60 720 480\nhttps://www.figma.com/board/B");
        let mut windows = parse(&text);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].tabs, legacy[0].tabs);
        windows[1].tabs[0].0 = Url::parse("https://figma.com/board/B/Name?token=x#secret").unwrap();
        assert_eq!(encode(&windows), text);
        assert_eq!(
            parse(&format!("{text}\nhttps://www.figma.com/file/A")),
            parse(&text)
        );
        assert_eq!(windows[0].frame.unwrap().x, -1200);
    }

    #[test]
    fn malformed_sections_do_not_leak_into_neighbors() {
        for bad in [
            "# win 0 1 2 3",
            "# window 1 2 3",
            "# window 1 2 3 4 5",
            "# window NaN 0 720 480",
            "# window 0 0 -1 480",
            "# window 0 0 720 0",
            "# window 2147483648 1 2 3",
            "# window 0 0 9999999 480",
        ] {
            let data = format!("{HOME}\n{bad}\n{HOME}\n# window 1 2 3 4\n{HOME}");
            let windows = parse(&data);
            assert_eq!(windows.len(), 2);
            assert_eq!(windows[0].tabs.len(), 1);
            assert_eq!(
                windows[1].frame,
                Some(Frame {
                    x: 1,
                    y: 2,
                    width: 720,
                    height: 480
                })
            );
        }
        let many = format!("# window 1 2 900 600\n{HOME}\n{HOME}\n").repeat(10);
        assert_eq!(
            parse(&many).iter().map(|w| w.tabs.len()).sum::<usize>(),
            LIMIT
        );
    }

    #[test]
    fn requires_reachable_top_edge_on_one_monitor() {
        let screen = Frame {
            x: 0,
            y: 0,
            width: 1440,
            height: 900,
        };
        let visible = |x, y| {
            Frame {
                x,
                y,
                width: 900,
                height: 600,
            }
            .visible_on(screen)
        };
        assert!(visible(-400, 20));
        assert!(!visible(-1440, 20));
        assert!(!visible(1430, 10));
        assert!(!visible(0, 890));
        assert!(!visible(0, -500));
        assert!(!visible(i32::MAX, i32::MIN));
        assert!(Frame { x: -1400, ..screen }.visible_on(Frame { x: -1440, ..screen }));
    }
}
