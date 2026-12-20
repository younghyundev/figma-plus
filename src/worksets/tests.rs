use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

fn temporary(test: impl FnOnce(&Path)) {
    let dir = std::env::temp_dir().join(format!("fp-sets-{}-{}", std::process::id(), unsafe {
        libc::arc4random()
    }));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("worksets.json");
    test(&file);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn sample() -> String {
    let group = "@12345678901234567890123456789012 red 0 4142";
    format!("# window -300 40 800 600\n* https://www.figma.com/design/A\n# window 200 50 900 650\n{group} https://www.figma.com/file/B\n+blue\n{group} https://www.figma.com/design/C")
}

#[test]
fn round_trip_private_file() {
    temporary(|file| {
        let mut sets = Sets::read(file).unwrap();
        sets.save("한글 / &".into(), sample(), false).unwrap();
        sets.write(file).unwrap();
        assert_eq!(
            fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let windows = Sets::read(file).unwrap().windows("한글 / &").unwrap();
        assert_eq!(windows.len(), 2);
        assert!(windows[0].tabs[0].1);
        assert_eq!(windows[0].frame.unwrap().x, -300);
        assert_eq!(windows[1].colors[&1], 4);
        let group = &windows[1].groups[&0];
        assert_eq!(group.name, "AB");
        assert!(!group.expanded);
        assert_eq!(group.color, 0);
        assert_eq!(session::encode(&windows), sample());
    })
}

#[test]
fn names_limit_and_overwrite() {
    assert_eq!(clean("  A\n\tB\0C  "), "A B C");
    assert_eq!(clean(&"가".repeat(61)), "가".repeat(60));
    let mut sets = Sets::default();
    assert!(sets.save("".into(), sample(), false).is_err());
    for i in 0..20 {
        sets.save(i.to_string(), sample(), false).unwrap();
    }
    assert!(sets.save("20".into(), sample(), false).is_err());
    assert!(sets.save("0".into(), sample(), false).is_err());
    sets.save("0".into(), sample(), true).unwrap();
    assert_eq!(sets.names().take(2).collect::<Vec<_>>(), ["0", "19"]);
}

#[test]
fn rename_and_delete() {
    temporary(|file| {
        let mut sets = Sets::default();
        for name in ["a", "b"] {
            sets.save(name.into(), sample(), false).unwrap();
        }
        assert!(sets.rename("a", "b".into()).is_err());
        sets.rename("a", "c".into()).unwrap();
        sets.delete("b").unwrap();
        sets.write(file).unwrap();
        let sets = Sets::read(file).unwrap();
        assert_eq!(sets.names().collect::<Vec<_>>(), ["c"]);
        assert!(sets.windows("c").is_ok());
    })
}

#[test]
fn reject_corrupt_file_and_empty_set() {
    temporary(|file| {
        for json in ["[", r#"[["x"]]"#, r#"[["x",42]]"#] {
            fs::write(file, json).unwrap();
            assert!(Sets::read(file).is_err());
        }
        let data = "# window 0 0 800 600\n+unknown";
        fs::write(file, serde_json::to_string(&[("x", data)]).unwrap()).unwrap();
        assert!(Sets::read(file).unwrap().windows("x").is_err());
        assert!(Sets::default()
            .save("x".into(), data.into(), false)
            .is_err());
    })
}

#[test]
fn compatible_small_window() {
    temporary(|file| {
        let mut sets = Sets::default();
        sets.save("x".into(), sample().replace("800 600", "400 300"), false)
            .unwrap();
        sets.write(file).unwrap();
        let frame = Sets::read(file).unwrap().windows("x").unwrap()[0]
            .frame
            .unwrap();
        assert_eq!((frame.width, frame.height), (720, 480));
    })
}

#[test]
fn compatible_metadata_and_color() {
    let data = sample().replace("+blue", "!future metadata\n+unknown");
    let windows = session::parse_set(&data).unwrap();
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[1].tabs.len(), 2);
    assert!(windows[1].colors.is_empty());
    assert_eq!(windows[1].groups[&1].name, "AB");
}

#[test]
fn compatible_blank_tab_capture() {
    let mut windows = session::parse_set(&sample()).unwrap();
    let w = &mut windows[1];
    let blank = Url::parse("about:blank").unwrap();
    let mut tabs = std::mem::take(&mut w.tabs);
    tabs.insert(1, (blank.clone(), false));
    w.tabs = ready_tabs(tabs.into_iter().map(Ok)).unwrap();
    assert!(ready_tabs(std::iter::once(Ok((blank, false))))
        .unwrap()
        .is_empty());
    let mut sets = Sets::default();
    sets.save("x".into(), session::encode(&windows), false)
        .unwrap();
    assert_eq!(session::encode(&sets.windows("x").unwrap()), sample());
}

#[test]
fn lone_new_file_tab_restores_as_plain_home() {
    let data =
        format!("# window 0 0 800 600\n+blue\n@12345678901234567890123456789012 red 0 4142 {HOME}");
    let mut chooser = session::parse_set(&data).unwrap().remove(0);
    chooser.tabs[0] = (Url::parse(tabs::NEW_FILE).unwrap(), true);
    assert!(chooser.colors.contains_key(&0));
    assert!(chooser.groups.contains_key(&0));
    let mut saved = session::Window {
        frame: chooser.frame,
        ..Default::default()
    };
    capture_tabs(
        &mut saved,
        vec![(chooser.tabs[0].0.clone(), chooser)],
        |tab| tab.tabs[0].0.as_str() == tabs::NEW_FILE,
        |saved, tab, _| *saved = tab,
    );
    assert!(saved.colors.is_empty());
    assert!(saved.groups.is_empty());
    let encoded = session::encode(&[saved]);
    assert_eq!(encoded, format!("# window 0 0 800 600\n{HOME}"));
    let restored = session::parse_set(&encoded).unwrap().remove(0);
    assert_eq!(restored.tabs, [(Url::parse(HOME).unwrap(), false)]);
    assert!(restored.colors.is_empty());
    assert!(restored.groups.is_empty());
}

#[test]
fn rollback_includes_partial_window_and_pins() {
    let mut live = vec!["existing", "first", "partial"];
    let mut closed = Vec::new();
    let result = with_rollback(
        |opened| {
            opened.push((1, vec!["first".into()]));
            opened.push((2, vec!["partial".into()]));
            Err("frame failed")
        },
        |host, ids| {
            closed.push(host);
            live.retain(|id| !ids.iter().any(|removed| removed == id));
        },
    );
    assert_eq!(result, Err("frame failed"));
    assert_eq!(closed, [2, 1]);
    assert_eq!(live, ["existing"]);
}

#[test]
fn skip_empty_window_and_remap_partial_group() {
    let windows = session::parse_set(&sample()).unwrap();
    let (remaining, first) = filter(windows, |url| {
        session::identity(url).filter(|s| !s.ends_with("/C"))
    });
    assert_eq!(first.as_deref(), Some("https://www.figma.com/design/A"));
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].tabs[0].0.path(), "/design/C");
    assert_eq!(remaining[0].groups[&0].name, "AB");
    assert_eq!(remaining[0].colors[&0], 4);
    assert!(
        filter(session::parse_set(&sample()).unwrap(), session::identity)
            .0
            .is_empty()
    );
}

#[test]
fn exclude_private_and_preloaded_tabs() {
    assert!(included(false, false));
    assert!(!included(true, false));
    assert!(!included(false, true));
}

#[test]
fn manual_save_has_no_startup_limit() {
    let data = (0..12)
        .map(|i| format!("# window 0 0 800 600\nhttps://www.figma.com/design/{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(session::parse(&data).len(), 8);
    assert_eq!(session::parse_set(&data).unwrap().len(), 12);
}
