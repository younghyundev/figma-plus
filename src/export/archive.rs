use super::{
    files::{publish, Temp},
    webp,
};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{BufReader, BufWriter, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use zip::{ZipArchive, ZipWriter};

const MAX_ENTRIES: usize = 10_000;
const MAX_ENTRY: u64 = 512 * 1024 * 1024;
const MAX_TOTAL: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(super) enum Notice {
    Unreadable,
    NoImages,
    Skipped(i32),
}

pub(super) fn extension(name: &str) -> Option<&str> {
    Path::new(name)
        .extension()?
        .to_str()
        .filter(|ext| ext.eq_ignore_ascii_case("zip"))
}

pub(super) fn save(temp: &Temp, target: &Path) -> Result<Option<Notice>, i32> {
    webp::serialized(|| {
        let stage = temp.0.with_file_name("encoded.zip");
        let (source, notice) = match rewrite(&temp.0, &stage) {
            Ok(n) => (&stage, (n > 0).then_some(Notice::Skipped(n))),
            Err(Failure::Original(reason)) => (&temp.0, Some(reason)),
            Err(Failure::Write) => return Err(0),
        };
        publish(source, target).map_err(|_| 0)?;
        Ok(notice)
    })
}

enum Failure {
    Original(Notice),
    Write,
}

fn writer_error(error: zip::result::ZipError) -> Failure {
    match error {
        zip::result::ZipError::Io(_) => Failure::Write,
        _ => Failure::Original(Notice::Unreadable),
    }
}

fn image_parts(name: &str) -> Option<(&str, &str)> {
    // Only inspect the literal final component so Path cannot normalize a trailing "/.".
    let file = name.rsplit('/').next()?;
    let ext = webp::extension(file)?;
    let (stem, _) = name.rsplit_once('.')?;
    Some((stem, ext))
}

fn webp_name(stem: &str, names: &mut BTreeSet<String>) -> Option<String> {
    let mut n = 1;
    loop {
        let candidate = if n == 1 {
            format!("{stem}.webp")
        } else {
            format!("{stem} ({n}).webp")
        };
        // zip 9.10 includes the 46-byte central directory header in its u16 limit.
        if candidate.len() > u16::MAX as usize - 46 {
            return None;
        }
        let key = candidate.to_lowercase();
        // A folder may exist only as a prefix of another entry.
        let prefix = format!("{key}/");
        let folder = names
            .range(prefix.clone()..)
            .next()
            .is_some_and(|n| n.starts_with(&prefix));
        if !folder && names.insert(key) {
            return Some(candidate);
        }
        n += 1;
    }
}

fn rewrite(source: &Path, stage: &Path) -> Result<i32, Failure> {
    use Failure::{Original, Write as OutputError};
    let invalid = || Original(Notice::Unreadable);
    let input = File::open(source).map_err(|_| invalid())?;
    let mut archive = ZipArchive::new(BufReader::new(input)).map_err(|_| invalid())?;
    if archive.len() > MAX_ENTRIES || archive.has_duplicate_names() {
        return Err(invalid());
    }
    // Reserve later originals before assigning any converted names.
    let mut decoded = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut total = 0u64;
    let mut images = false;
    for i in 0..archive.len() {
        let entry = archive.by_index_data(i).map_err(|_| invalid())?;
        total = total.saturating_add(entry.size());
        if entry.encrypted() || entry.size() > MAX_ENTRY || total > MAX_TOTAL || entry.is_symlink()
        {
            return Err(invalid());
        }
        let name = entry.name().map_err(|_| invalid())?;
        images |= entry.is_file() && image_parts(&name).is_some();
        names.insert(name.trim_end_matches('/').to_lowercase());
        if !decoded.insert(name.into_owned()) {
            return Err(invalid());
        }
    }
    if !images {
        return Err(Original(Notice::NoImages));
    }
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(stage)
        .map_err(|_| OutputError)?;
    let mut output = ZipWriter::new(BufWriter::new(file));
    let mut skipped = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| invalid())?;
        let mut name = entry.name().map_err(|_| invalid())?.into_owned();
        let options = entry.options();
        let dir = entry.is_dir();
        let size = entry.size();
        let mut bytes = Vec::new();
        // Read through EOF for CRC validation, but never trust the declared size.
        entry
            .take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| invalid())?;
        if bytes.len() as u64 != size {
            return Err(invalid());
        }
        if dir {
            if !bytes.is_empty() {
                return Err(invalid());
            }
            output.add_directory(name, options).map_err(writer_error)?;
            continue;
        }
        let mut data = bytes.as_slice();
        let encoded;
        if let Some((stem, ext)) = image_parts(&name) {
            if let Some((image, candidate)) = webp::Encoder::from_bytes(data, ext)
                .and_then(|image| webp_name(stem, &mut names).map(|candidate| (image, candidate)))
            {
                encoded = image;
                data = encoded.bytes();
                name = candidate;
            } else {
                skipped += 1;
            }
        }
        output.start_file(name, options).map_err(writer_error)?;
        output.write_all(data).map_err(|_| OutputError)?;
    }
    output
        .finish()
        .map_err(writer_error)?
        .flush()
        .map_err(|_| OutputError)?;
    Ok(skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Cursor};
    use zip::write::SimpleFileOptions;

    const PNG: &[u8] = include_bytes!("fixture.png");
    const JPEG: &[u8] = include_bytes!("rotated.jpg");

    fn pack(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::from_date_and_time(2025, 3, 4, 5, 6, 8).unwrap());
        for &(name, data) in entries {
            if name.ends_with('/') {
                writer.add_directory(name, opts).unwrap();
            } else {
                writer.start_file(name, opts).unwrap();
                writer.write_all(data).unwrap();
            }
        }
        writer.finish().unwrap().into_inner()
    }

    fn convert(input: &[u8], notice: Option<Notice>) -> Vec<u8> {
        let job = super::super::job("a", super::super::Choice::Waiting);
        let target = job.temp.0.with_file_name("edited.zip");
        fs::write(&job.temp.0, input).unwrap();
        let job = super::super::Job {
            name: "icons.ZiP".into(),
            choice: super::super::Choice::WebP(target.clone()),
            ..job
        };
        assert_eq!(super::super::save(&job), Ok(notice));
        fs::read(target).unwrap()
    }

    fn pixels(bytes: &[u8], dims: (i32, i32)) -> Vec<u8> {
        let (mut w, mut h) = (0, 0);
        unsafe {
            let ptr = libwebp_sys::WebPDecodeRGBA(bytes.as_ptr(), bytes.len(), &mut w, &mut h);
            assert!(!ptr.is_null());
            assert_eq!((w, h), dims);
            let result = std::slice::from_raw_parts(ptr, (4 * w * h) as usize).to_vec();
            libwebp_sys::WebPFree(ptr.cast());
            result
        }
    }

    #[test]
    fn only_literal_image_filenames_are_converted() {
        let mut entries = vec![
            ("a.png/.", PNG),
            ("a.png/./.", PNG),
            ("a.png/..", PNG),
            (".png", PNG),
            ("dir/.png", PNG),
        ];
        let input = pack(&entries);
        assert_eq!(convert(&input, Some(Notice::NoImages)), input);

        entries.push(("dir/b.PNG", PNG));
        let mut zip = ZipArchive::new(Cursor::new(convert(&pack(&entries), None))).unwrap();
        for (i, (name, original)) in entries.iter().enumerate() {
            let mut file = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            if *name == "dir/b.PNG" {
                assert_eq!(file.name().unwrap(), "dir/b.webp");
                pixels(&data, (2, 2));
            } else {
                assert_eq!(file.name().unwrap(), *name);
                assert_eq!(data, *original);
            }
        }
    }

    #[test]
    fn mixed_entries_keep_order_paths_and_pixels() {
        let input = pack(&[
            ("sub/", b""),
            ("sub/a.PNG", PNG),
            ("sub/a.JpEg", JPEG),
            ("sub/a.WEBP", b"old"),
            ("b.svg", b"<svg/>"),
            ("doc.pdf", b"%PDF"),
            ("a.jpg", JPEG),
            ("p3.png", include_bytes!("p3.png")),
        ]);
        let mut zip = ZipArchive::new(Cursor::new(convert(&input, None))).unwrap();
        assert_eq!(zip.len(), 8);
        for (i, name) in [
            "sub/",
            "sub/a (2).webp",
            "sub/a (3).webp",
            "sub/a.WEBP",
            "b.svg",
            "doc.pdf",
            "a.webp",
            "p3.webp",
        ]
        .iter()
        .enumerate()
        {
            let mut file = zip.by_index(i).unwrap();
            assert_eq!(file.name().unwrap(), *name);
            assert_eq!(file.last_modified().unwrap().year(), 2025);
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            match i {
                0 => assert!(file.is_dir() && data.is_empty()),
                1 => assert_eq!(
                    pixels(&data, (2, 2)),
                    [255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 0, 0, 0, 0, 255, 255]
                ),
                2 | 6 => assert_eq!(
                    pixels(&data, (2, 3))
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| p[0] / 40)
                        .collect::<Vec<_>>(),
                    [3, 0, 4, 1, 5, 2]
                ),
                3 => assert_eq!(data, b"old"),
                4 => assert_eq!(data, b"<svg/>"),
                5 => assert_eq!(data, b"%PDF"),
                _ => assert!(data.windows(4).any(|v| v == b"ICCP")),
            }
        }
    }

    #[test]
    fn skipped_images_are_counted_and_unchanged() {
        let entries: [(&str, &[u8]); 3] = [
            ("large.png", include_bytes!("large.png")),
            ("animated.png", include_bytes!("animated.png")),
            ("bad.jpg", b"bad"),
        ];
        let mut zip = ZipArchive::new(Cursor::new(convert(
            &pack(&entries),
            Some(Notice::Skipped(3)),
        )))
        .unwrap();
        for (name, expected) in entries {
            let mut data = Vec::new();
            zip.by_name(name).unwrap().read_to_end(&mut data).unwrap();
            assert_eq!(data, expected);
        }
    }

    #[test]
    fn original_zip_on_invalid_empty_or_oversized_input() {
        let mut large = pack(&[("a.png", PNG)]);
        let offset = large.windows(4).position(|v| v == b"PK\x01\x02").unwrap() + 24;
        large[offset..offset + 4].copy_from_slice(&(MAX_ENTRY as u32 + 1).to_le_bytes());
        for (input, reason) in [
            (large, Notice::Unreadable),
            (b"bad".to_vec(), Notice::Unreadable),
            (pack(&[("a.svg", b"svg")]), Notice::NoImages),
        ] {
            assert_eq!(convert(&input, Some(reason)), input);
        }
    }

    #[test]
    fn damaged_or_encrypted_member_keeps_the_whole_archive() {
        let source = pack(&[("a.png", PNG), ("b.jpg", JPEG)]);
        let central = source.windows(4).rposition(|v| v == b"PK\x01\x02").unwrap();
        let local = source.windows(4).rposition(|v| v == b"PK\x03\x04").unwrap();
        // Change the CRC or encryption flag in both headers of the second entry.
        for (a, b) in [(14, 16), (6, 8)] {
            let mut bytes = source.clone();
            bytes[local + a] ^= 1;
            bytes[central + b] ^= 1;
            assert_eq!(convert(&bytes, Some(Notice::Unreadable)), bytes);
        }
    }

    #[test]
    fn duplicate_decoded_names_keep_the_original_zip() {
        let mut input = pack(&[("é.png", PNG), ("x.png", PNG)]);
        // Encode the second name as CP437 in both headers.
        for (signature, flags, name) in [(b"PK\x03\x04", 6, 30), (b"PK\x01\x02", 8, 46)] {
            let offset = input.windows(4).rposition(|v| v == signature).unwrap();
            input[offset + flags + 1] &= !0x08;
            input[offset + name] = 0x82;
        }
        let zip = ZipArchive::new(Cursor::new(&input)).unwrap();
        assert!(!zip.has_duplicate_names());
        for i in 0..2 {
            assert_eq!(zip.by_index_data(i).unwrap().name().unwrap(), "é.png");
        }
        assert_eq!(convert(&input, Some(Notice::Unreadable)), input);
    }

    #[test]
    fn overlong_webp_name_keeps_only_that_image_unchanged() {
        let name = format!("{}.png", "a".repeat(65_489 - 4));
        let input = pack(&[(&name, PNG), ("b.png", PNG)]);
        let output = convert(&input, Some(Notice::Skipped(1)));
        let mut zip = ZipArchive::new(Cursor::new(output)).unwrap();
        let mut bytes = Vec::new();
        zip.by_name(&name).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, PNG);
        let converted = zip.by_index(1).unwrap();
        assert_eq!(converted.name().unwrap(), "b.webp");
        assert_eq!(converted.compression(), zip::CompressionMethod::Deflated);
    }

    #[test]
    fn original_zip_when_even_the_original_name_exceeds_writer_limit() {
        // Extend a single entry beyond ZipWriter's limit in both headers.
        let mut input = pack(&[("a.png", PNG)]);
        let central = input.windows(4).rposition(|v| v == b"PK\x01\x02").unwrap();
        let end = input.len() - 22;
        let extra = u16::MAX as usize - 5;
        for offset in [end + 12, end + 16] {
            let field = &mut input[offset..offset + 4];
            let value = u32::from_le_bytes(field.try_into().unwrap());
            field.copy_from_slice(&(value + extra as u32).to_le_bytes());
        }
        for (length, name) in [(central + 28, central + 46), (26, 30)] {
            input[length..length + 2].copy_from_slice(&u16::MAX.to_le_bytes());
            input.splice(name..name, std::iter::repeat_n(b'a', extra));
        }
        let mut zip = ZipArchive::new(Cursor::new(&input)).unwrap();
        assert_eq!(zip.by_index(0).unwrap().name().unwrap().len(), 65_535);
        assert_eq!(convert(&input, Some(Notice::Unreadable)), input);
    }

    #[test]
    fn staging_failure_keeps_existing_file() {
        let temp = Temp::new().unwrap();
        fs::write(&temp.0, pack(&[("a.png", PNG)])).unwrap();
        fs::write(temp.0.with_file_name("encoded.zip"), b"busy").unwrap();
        let target = temp.0.with_extension("zip");
        fs::write(&target, b"old").unwrap();
        assert_eq!(save(&temp, &target), Err(0));
        assert_eq!(fs::read(target).unwrap(), b"old");
    }
}
