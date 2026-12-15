use crate::Url;
use std::{
    ffi::{c_char, CStr},
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

extern "C" {
    fn fp_uuid() -> *mut c_char;
}

// fp_uuid returns a strdup copy owned by the caller.
fn take_string(raw: *mut c_char) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    unsafe {
        let value = CStr::from_ptr(raw).to_string_lossy().into_owned();
        libc::free(raw.cast());
        Some(value)
    }
}

pub(super) fn temporary(dir: &Path) -> io::Result<PathBuf> {
    let id = take_string(unsafe { fp_uuid() }).ok_or(io::ErrorKind::OutOfMemory)?;
    Ok(dir.join(format!(".figma-export-{id}")))
}

pub(super) fn directory(settings: &Path) -> Option<PathBuf> {
    let dir = PathBuf::from(fs::read_to_string(settings).ok()?);
    (dir.is_absolute() && dir.is_dir()).then_some(dir)
}

pub(super) fn restore_extension(mut target: PathBuf, suggested: &Path) -> PathBuf {
    if target.extension().is_none_or(|s| s.is_empty()) {
        if let Some(ext) = suggested.extension() {
            target.set_extension(ext);
        }
    }
    target
}

pub(super) fn private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)
}

fn root() -> io::Result<PathBuf> {
    let path = std::env::temp_dir().join("figma-plus-downloads");
    match private_dir(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(path)
}

pub(crate) fn cleanup() {
    if let Ok(dir) = root() {
        cleanup_in(&dir);
    }
}

fn cleanup_in(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|s| s.split_once("-"))
            .and_then(|(pid, _)| pid.parse::<i32>().ok())
            .filter(|p| *p > 0)
        else {
            continue;
        };
        // PID reuse merely postpones cleanup. Never remove a live process's files.
        if unsafe { libc::kill(pid, 0) } == -1
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new() -> io::Result<Self> {
        let dir = root()?.join(format!(
            "{}-{}",
            std::process::id(),
            take_string(unsafe { fp_uuid() }).ok_or(io::ErrorKind::OutOfMemory)?
        ));
        private_dir(&dir)?;
        Ok(Self(dir.join("download")))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        // Remove the directory too, so WebKit cannot create a late file after close.
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

pub(super) fn publish(source: &Path, target: &Path) -> io::Result<()> {
    match fs::rename(source, target) {
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => copy_across(source, target),
        result => result,
    }
}

fn copy_across(source: &Path, target: &Path) -> io::Result<()> {
    let stage = temporary(target.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let mut input = fs::File::open(source)?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&stage)?;
    let copied = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
    drop(output);
    let result = copied.and_then(|_| fs::rename(&stage, target));
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}

pub(super) fn suggested(path: &Path, downloads: &Path, url: &Url) -> String {
    let name = (path != downloads)
        .then(|| path.file_name()?.to_str())
        .flatten()
        .unwrap_or("");
    let base = name.split('.').next().unwrap_or_default();
    let mut original = None;
    if let Some((stem, n)) = base.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) {
        if n.parse::<u32>().is_ok_and(|i| i > 0 && i.to_string() == n) {
            let candidate = format!("{stem}{}", &name[base.len()..]);
            if downloads.join(&candidate).exists() {
                original = Some(candidate);
            }
        }
    }
    let name = original.as_deref().unwrap_or(name);
    let clean = |s: &str| {
        s.trim().replace(
            |c: char| c.is_control() || matches!(c, '/' | '\\' | ':'),
            "_",
        )
    };
    let result = [
        Some(name),
        url.path_segments().and_then(|mut parts| parts.next_back()),
    ]
    .into_iter()
    .flatten()
    .map(clean)
    .find(|s| !matches!(s.as_str(), "" | "." | ".."))
    .unwrap_or_else(|| "Untitled".into());
    result
}

#[cfg(test)]
mod tests {
    use super::super::{job, Choice};
    use super::*;
    use crate::session;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn filename_and_directory() {
        let name = Path::new("a.b.png");
        for (input, output) in [
            ("item", "item.png"),
            ("item.", "item.png"),
            ("item.svg", "item.svg"),
        ] {
            assert_eq!(restore_extension(input.into(), name), Path::new(output));
        }
        let folder = std::env::temp_dir();
        let settings = temporary(&folder).unwrap();
        session::save(&settings, folder.to_str().unwrap()).unwrap();
        assert_eq!(directory(&settings), Some(folder));
        assert_eq!(
            settings.metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
        for invalid in [".", "", settings.to_str().unwrap()] {
            session::save(&settings, invalid).unwrap();
            assert_eq!(directory(&settings), None);
        }
        fs::remove_file(settings).unwrap();
    }
    #[test]
    fn restore_wry_names() {
        let dir = temporary(&std::env::temp_dir()).unwrap();
        private_dir(&dir).unwrap();
        let url = Url::parse("https://figma.com/file.svg").unwrap();
        for (original, numbered) in [
            ("icon.2x.png", "icon (2).2x.png"),
            ("Frame 1.png", "Frame 1 (1).png"),
        ] {
            let path = dir.join(numbered);
            assert_eq!(suggested(&path, &dir, &url), numbered);
            fs::write(dir.join(original), "old").unwrap();
            assert_eq!(suggested(&path, &dir, &url), original);
        }
        assert_eq!(suggested(&dir, &dir, &url), "file.svg");
        assert_eq!(
            suggested(Path::new(""), &dir, &Url::parse("data:,abc").unwrap()),
            "Untitled"
        );
        assert_eq!(suggested(Path::new("a\nb\\c"), &dir, &url), "a_b_c");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cleanup_preserves_live_process() {
        let dir = temporary(&std::env::temp_dir()).unwrap();
        private_dir(&dir).unwrap();
        let active = dir.join(format!("{}-active", std::process::id()));
        let stale = dir.join("2147483647-stale");
        for path in [&active, &stale] {
            private_dir(path).unwrap();
            fs::write(path.join("download"), "partial").unwrap();
        }
        cleanup_in(&dir);
        assert!(active.join("download").is_file());
        assert!(!stale.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn staged_copy() {
        let j = job("a", Choice::Waiting);
        let dir = j.temp.0.parent().unwrap();
        let target = dir.join("target");
        fs::write(&j.temp.0, "new").unwrap();
        fs::write(&target, "old").unwrap();
        copy_across(&j.temp.0, &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        fs::create_dir(dir.join("folder")).unwrap();
        assert!(copy_across(&j.temp.0, &dir.join("folder")).is_err());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
    }
}
