use super::{
    files::{private_dir, temporary},
    queue::{Choice, Key, Queue},
};
use crate::{Tab, Url};
use std::{fs, io, path::PathBuf};

pub(super) fn log_finished(queue: &Queue, key: &Key, success: bool) {
    let mut pending = queue
        .jobs
        .iter()
        .filter(|j| &j.key == key && !j.finished)
        .peekable();
    if pending.peek().is_none() {
        eprintln!(
            "No matching request for completed transfer on webview {}",
            key.0
        );
    }
    for job in pending {
        if success {
            eprintln!("{} transfer complete", job.name);
        } else {
            eprintln!(
                "{} transfer failed: WebKit returned success=false",
                job.name
            );
        }
    }
}

pub(crate) struct Smoke(pub(super) Option<PathBuf>);
impl Smoke {
    pub(super) fn choice(&self, tab: &Tab, url: &Url, name: &str) -> Result<Choice, String> {
        let Some(path) = &self.0 else {
            return Ok(Choice::Waiting);
        };
        if !tab.private() {
            return Err("smoke test requires a private tab".into());
        }
        if url.scheme() != "blob" {
            return Err("smoke test requires a blob URL".into());
        }
        if !matches!(name, "fixture.txt" | "fixture-2.txt") {
            return Err(format!("unexpected filename {name}"));
        }
        eprintln!("Download request accepted for {name}");
        Ok(Choice::Save(path.with_file_name(name)))
    }

    pub fn new(enabled: bool) -> io::Result<Self> {
        if !enabled {
            return Ok(Self(None));
        }
        let dir = temporary(&std::env::temp_dir())?;
        private_dir(&dir)?;
        Ok(Self(Some(dir.join("fixture.txt"))))
    }
    pub fn check(&self) {
        let path = self.0.as_ref().unwrap();
        let mut errors = Vec::new();
        for (name, expected) in [
            ("fixture.txt", "figma-plus"),
            ("fixture-2.txt", "figma-plus-2"),
        ] {
            match fs::read(path.with_file_name(name)) {
                Ok(data) if data == expected.as_bytes() => (),
                Ok(data) => errors.push(format!("Unexpected contents of {name}: {data:?}")),
                Err(err) => errors.push(format!("Could not read {name}: {err}")),
            }
        }
        if let Err(err) = fs::remove_dir_all(path.parent().unwrap()) {
            errors.push(format!("Could not remove test directory: {err}"));
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
        eprintln!("Both blob downloads OK");
    }
}
