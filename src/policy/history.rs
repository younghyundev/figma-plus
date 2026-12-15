use super::{Closed, Policy, State};
use crate::{session, strip, AppHandle, Manager, Url, HOME};
use std::{collections::HashSet, fs, path::Path};

pub(super) const LIMIT: usize = 12;

fn title(url: &Url, korean: bool) -> String {
    let mut parts = url.path().trim_start_matches('/').split('/');
    let name = match (parts.next(), korean) {
        (Some("design" | "file"), true) => "디자인",
        (Some("design" | "file"), false) => "Design",
        (Some("board"), _) => "FigJam",
        (Some("slides"), _) => "Slides",
        (Some("proto"), true) => "프로토타입",
        (Some("proto"), false) => "Prototype",
        _ => return if korean { "파일" } else { "Files" }.into(),
    };
    // Only validated ASCII keys reach this point.
    let key = parts.next().unwrap();
    if key.len() > 5 {
        format!("{name} · {}…", &key[..5])
    } else {
        format!("{name} · {key}")
    }
}

pub fn restore(state: &State, path: &Path, korean: bool) {
    let Ok(data) = fs::read_to_string(path) else {
        return;
    };
    let mut seen = HashSet::new();
    let closed = data
        .lines()
        .filter_map(|line| {
            let url = Url::parse(line).ok()?;
            if line != HOME && session::document(&url).as_deref() != Some(line) {
                return None;
            }
            let id = session::identity(&url).unwrap_or_else(|| HOME.into());
            seen.insert(id).then_some(url)
        })
        .take(LIMIT)
        .enumerate()
        .map(|(index, url)| Closed {
            id: format!("restored-{index}"),
            title: title(&url, korean),
            url,
        })
        .collect();
    let mut policy = state.lock().unwrap();
    policy.closed = closed;
    policy.last_closed = addresses(&policy);
}

fn addresses(policy: &Policy) -> String {
    let mut data = String::new();
    for item in &policy.closed {
        data.push_str(item.url.as_str());
        data.push('\n');
    }
    data
}

pub fn save_closed(app: &AppHandle) {
    if !app.state::<strip::State>().lock().unwrap().persist {
        return;
    }
    if let Ok(dir) = app.path().app_local_data_dir() {
        snapshot(&app.state::<State>(), &dir.join("closed.txt"));
    }
}

fn snapshot(state: &State, path: &Path) {
    let data = {
        let policy = state.lock().unwrap();
        let data = addresses(&policy);
        if data == policy.last_closed {
            return;
        }
        data
    };
    if session::save(path, &data).is_ok() {
        state.lock().unwrap().last_closed = data;
    } else {
        eprintln!("Could not save closed tabs");
    }
}

#[cfg(test)]
mod tests {
    use super::super::reopen_url;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn closed_history_round_trip() {
        let path =
            std::env::temp_dir().join(format!("figma-plus-closed-{}.txt", std::process::id()));
        let state = State::default();
        for i in 0..15 {
            let url = Url::parse(&format!(
                "https://figma.com/design/{i}/Secret?node-id=1#fragment"
            ))
            .unwrap();
            assert!(reopen_url(url.clone(), true).is_none());
            state.lock().unwrap().push(Closed {
                id: i.to_string(),
                title: "Secret".into(),
                url: reopen_url(url, false).unwrap(),
            });
        }
        let files = Url::parse("https://figma.com/files/team/secret?x").unwrap();
        assert!(reopen_url(files.clone(), true).is_none());
        assert_eq!(reopen_url(files, false).unwrap().as_str(), HOME);
        snapshot(&state, &path);
        let data = fs::read_to_string(&path).unwrap();
        let expected: String = (3..15)
            .rev()
            .map(|i| format!("https://www.figma.com/design/{i}\n"))
            .collect();
        assert_eq!(data, expected);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let loaded = State::default();
        restore(&loaded, &path, false);
        assert_eq!(loaded.lock().unwrap().closed[0].title, "Design · 14");
        // An unchanged snapshot must leave even an externally edited file untouched.
        let edited = format!(
            "https://evil.test/design/A\n\
             https://www.figma.com/design/a%2Fb\n\
             https://www.figma.com/design/A?q\n\
             * {HOME}\n{HOME}\n{HOME}\nhttps://www.figma.com/file/14\n{data}"
        );
        fs::write(&path, &edited).unwrap();
        snapshot(&loaded, &path);
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);
        restore(&loaded, &path, true);
        {
            let mut p = loaded.lock().unwrap();
            assert_eq!(p.closed.len(), LIMIT);
            assert_eq!(p.closed[0].url.as_str(), HOME);
            assert_eq!(p.closed[1].url.path(), "/file/14");
            assert_eq!(p.closed[11].url.path(), "/design/4");
            p.closed.clear();
        }
        snapshot(&loaded, &path);
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn restored_titles() {
        for (kind, en, ko) in [
            ("file", "Design", "디자인"),
            ("design", "Design", "디자인"),
            ("board", "FigJam", "FigJam"),
            ("slides", "Slides", "Slides"),
            ("proto", "Prototype", "프로토타입"),
        ] {
            let url = Url::parse(&format!("https://www.figma.com/{kind}/AbC1234")).unwrap();
            assert_eq!(title(&url, false), format!("{en} · AbC12…"));
            assert_eq!(title(&url, true), format!("{ko} · AbC12…"));
        }
        assert_eq!(title(&Url::parse(HOME).unwrap(), false), "Files");
    }
}
