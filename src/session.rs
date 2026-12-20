use crate::strip::groups::{TabGroup, COLORS};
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
    pub colors: std::collections::BTreeMap<usize, usize>,
    pub groups: std::collections::BTreeMap<usize, TabGroup>,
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
        for (i, (url, pinned)) in window.tabs.iter().enumerate() {
            let prefix = if *pinned {
                "* ".to_owned()
            } else if let Some(g) = window.groups.get(&i) {
                use std::fmt::Write as _;
                let mut name = String::new();
                for byte in g.name.bytes() {
                    write!(name, "{byte:02x}").unwrap();
                }
                format!(
                    "@{} {} {} {} ",
                    g.id,
                    COLORS[g.color],
                    u8::from(g.expanded),
                    name
                )
            } else {
                String::new()
            };
            if let Some(&color) = window.colors.get(&i) {
                lines.push(format!("+{}", COLORS[color]));
            }
            lines.push(prefix + &document(url).unwrap_or_else(|| HOME.into()));
        }
    }
    lines.join("\n")
}

fn metadata(text: &str, index: usize) -> Option<(TabGroup, &str)> {
    let mut fields = text.strip_prefix('@')?.splitn(5, ' ');
    let id = fields.next()?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let color = fields.next()?;
    let color = COLORS.iter().position(|c| *c == color).unwrap_or(index % 8);
    let expanded = match fields.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    let hex = fields.next()?;
    if !hex.is_ascii() || !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let mut name = String::from_utf8(bytes).ok()?;
    if name.chars().any(char::is_control) {
        name = TabGroup::new(index, crate::desktop::korean()).name;
    }
    if name.trim().is_empty() {
        return None;
    }
    Some((
        TabGroup {
            id: id.into(),
            name,
            color,
            expanded,
        },
        fields.next()?,
    ))
}

pub fn parse(data: &str) -> Vec<Window> {
    decode(data, true)
}

// A manual save has no startup budget. Resolve duplicates against live tabs later.
pub fn parse_set(data: &str) -> Option<Vec<Window>> {
    let windows = decode(data, false);
    (!windows.is_empty() && windows.iter().all(|w| !w.tabs.is_empty())).then_some(windows)
}

fn decode(data: &str, startup: bool) -> Vec<Window> {
    let mut seen = std::collections::HashSet::new();
    let mut windows = Vec::new();
    let mut current = Window::default();
    let mut valid = true;
    let mut count = 0;
    let mut pending_color = None;
    for line in data.lines() {
        let color = pending_color.take();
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
        if let Some(name) = line.strip_prefix('+') {
            pending_color = COLORS.iter().position(|&c| c == name);
            continue;
        }
        let ordinal = current
            .groups
            .values()
            .map(|s| &s.id)
            .collect::<std::collections::HashSet<_>>()
            .len();
        let (set, line) = metadata(line, ordinal).map_or_else(
            || {
                let url = line
                    .strip_prefix('@')
                    .and_then(|v| v.splitn(5, ' ').nth(4))
                    .unwrap_or(line);
                (None, url)
            },
            |(s, url)| (Some(s), url),
        );
        let pinned = line.starts_with("* ");
        let line = line.strip_prefix("* ").unwrap_or(line);
        let Ok(url) = Url::parse(line) else { continue };
        if line != HOME && document(&url).as_deref() != Some(line) {
            continue;
        }
        if startup && identity(&url).is_some_and(|id| !seen.insert(id)) {
            continue;
        }
        if let Some(s) = set.filter(|_| !pinned) {
            let i = current.tabs.len();
            let prior = current.groups.iter().rev().find(|(_, v)| v.id == s.id);
            if let Some((&prev, old)) = prior {
                if prev + 1 == i {
                    current.groups.insert(i, old.clone());
                }
            } else {
                current.groups.insert(i, s);
            }
        }
        if let Some(c) = color {
            current.colors.insert(current.tabs.len(), c);
        }
        current.tabs.push((url, pinned));
        count += 1;
        if startup && count == LIMIT {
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

#[test]
fn tab_colors_round_trip_with_pins_and_groups() {
    let doc = "https://www.figma.com/design/Example";
    let group = "@0123456789abcdef0123456789abcdef green 1 41 https://www.figma.com/board/B";
    let legacy = format!("* {HOME}\n{group}\n{doc}");
    let mut windows = parse(&legacy);
    assert!(windows[0].colors.is_empty());
    assert_eq!(windows[0].groups.len(), 1);
    windows[0].colors.extend([(0, 0), (1, 7), (2, 4)]);
    let text = encode(&windows);
    assert_eq!(
        text,
        format!("+red\n* {HOME}\n+grey\n{group}\n+blue\n{doc}")
    );
    assert_eq!(parse(&text), windows);
    let mut old_lines = Vec::new();
    for line in text.lines() {
        if line.starts_with('+') {
            assert!(Url::parse(line).is_err());
        } else {
            old_lines.push(line);
        }
    }
    assert_eq!(old_lines.join("\n"), legacy);
    windows[0].colors.remove(&1);
    assert_eq!(parse(&text.replace("+grey", "+unknown")), windows);
}

#[test]
fn tab_colors_expire_on_rejection_and_window_boundaries() {
    let doc = "https://www.figma.com/design/A";
    let header = "# window 0 0 900 600";
    let text = format!(
        "+red\nbad\n{doc}\n+blue\n{doc}\n{HOME}\n+green\n{header}\n{HOME}\n\
         # invalid\n+red\n{doc}\n{header}\n{HOME}\n+blue\n{HOME}"
    );
    let windows = parse(&text);
    assert_eq!(windows.len(), 3);
    assert!(windows[0].colors.is_empty());
    assert!(windows[1].colors.is_empty());
    assert_eq!(windows[2].colors, [(1, 4)].into());
}

#[test]
fn groups_survive_admission_and_untrusted_names() {
    let mut w = Window::default();
    let mut g = TabGroup::new(3, false);
    g.name = " # window 1 2 3 4 한글 / # ".into();
    g.expanded = false;
    for i in 0..10 {
        w.tabs.push((
            Url::parse(&format!("https://www.figma.com/design/{i}")).unwrap(),
            false,
        ));
        if i >= 6 {
            w.groups.insert(i, g.clone());
        }
    }
    let text = encode(&[w]);
    assert_eq!(text.lines().count(), 10);
    let parsed = parse(&text);
    assert_eq!(parsed[0].tabs.len(), LIMIT);
    assert_eq!(parsed[0].groups.len(), 2);
    assert_eq!(parsed[0].groups[&7], g);
    assert_eq!(parse(&encode(&parsed)), parsed);
    assert_eq!(
        parse(&text.replace(" green ", " invalid "))[0].groups[&6].color,
        0
    );
    assert!(parse(HOME)[0].groups.is_empty());
}

#[test]
fn malformed_group_keeps_tab_and_control_names_reset() {
    let line = format!("@{} red 2 410042 {HOME}", "a".repeat(32));
    let saved = parse(&line);
    assert_eq!(saved[0].tabs.len(), 1);
    assert!(saved[0].groups.is_empty());
    for hex in ["410042", "0a", "0d", "7f"] {
        let saved = parse(&line.replace(" 2 ", " 0 ").replace("410042", hex));
        assert_eq!(
            saved[0].groups[&0].name,
            TabGroup::new(0, crate::desktop::korean()).name
        );
    }
}
