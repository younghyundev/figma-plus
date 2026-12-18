use super::{
    files::{private_dir, temporary},
    queue::{Choice, Key, Queue},
};
use crate::{Tab, Url};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    path::PathBuf,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub(super) fn fixture_zip() -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("icons/icon.png", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(PNG).unwrap();
    writer.finish().unwrap().into_inner()
}

fn zipped_image(path: &std::path::Path) -> io::Result<Vec<u8>> {
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    let mut data = Vec::new();
    zip.by_name("icons/icon.webp")?.read_to_end(&mut data)?;
    Ok(data)
}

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

const PNG: &[u8] = include_bytes!("fixture.png");
const JPEG: &[u8] = include_bytes!("fixture.jpg");

extern "C" {
    fn fp_check_format() -> i32;
}

pub(crate) struct Smoke(pub(super) Option<PathBuf>);
impl Smoke {
    pub(crate) fn downloads() -> String {
        // Exercise the popup on the main queue without presenting a save panel.
        assert_eq!(unsafe { fp_check_format() }, 1);
        let fixtures = serde_json::json!([
            ["fixture.txt", "text/plain", "figma-plus"],
            ["fixture-2.txt", "text/plain", "figma-plus-2"],
            ["convert-png.png", "image/png", PNG],
            ["convert-jpg.jpg", "image/jpeg", JPEG],
            ["original.png", "image/png", PNG],
            ["original.jpg", "image/jpeg", JPEG],
            ["convert.zip", "application/zip", fixture_zip()]
        ]);
        format!(
            r#"{fixtures}.forEach(([name,type,data],i)=>setTimeout(()=>{{
            const a=document.createElement('a');
            a.href=URL.createObjectURL(new Blob([typeof data==='string'?data:new Uint8Array(data)],{{type}}));
            a.download=name;
            document.body.append(a);
            a.click();
            a.remove();
        }},i*300))"#
        )
    }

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
        Self::fixture_choice(path, name)
    }

    pub(super) fn fixture_choice(path: &std::path::Path, name: &str) -> Result<Choice, String> {
        let target = path.with_file_name(name);
        let choice = match name {
            "fixture.txt" | "fixture-2.txt" | "original.png" | "original.jpg" => {
                Choice::Save(target)
            }
            "convert.zip" => Choice::WebP(target),
            "convert-png.png" | "convert-jpg.jpg" => Choice::WebP(target.with_extension("webp")),
            _ => return Err(format!("unexpected filename {name}")),
        };
        eprintln!("Download request accepted for {name}");
        Ok(choice)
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
            ("fixture.txt", b"figma-plus".as_slice()),
            ("fixture-2.txt", b"figma-plus-2"),
            ("original.png", PNG),
            ("original.jpg", JPEG),
        ] {
            match fs::read(path.with_file_name(name)) {
                Ok(data) if data == expected => (),
                Ok(data) => errors.push(format!("Unexpected contents of {name}: {data:?}")),
                Err(err) => errors.push(format!("Could not read {name}: {err}")),
            }
        }
        for name in ["convert-png.webp", "convert-jpg.webp", "convert.zip"] {
            let file = path.with_file_name(name);
            let data = if name == "convert.zip" {
                zipped_image(&file)
            } else {
                fs::read(file)
            }
            .unwrap_or_default();
            let (mut w, mut h) = (0, 0);
            if !data.starts_with(b"RIFF")
                || data.get(8..12) != Some(b"WEBP")
                || unsafe { libwebp_sys::WebPGetInfo(data.as_ptr(), data.len(), &mut w, &mut h) }
                    != 1
                || (w, h) != (2, 2)
            {
                errors.push(format!("Missing or invalid WebP: {name}"));
            }
        }
        if let Err(err) = fs::remove_dir_all(path.parent().unwrap()) {
            errors.push(format!("Could not remove test directory: {err}"));
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
        eprintln!("Both blob downloads OK. Original images and WebP conversions OK");
    }
}
