use super::files::{publish, Temp};
use libwebp_sys::*;
use std::{
    ffi::{c_char, c_void, CString},
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    slice,
    sync::Mutex,
};

type Consume = unsafe extern "C" fn(*mut c_void, *const u8, i32, i32, *const u8, usize) -> i32;
extern "C" {
    fn fp_decode_bytes(bytes: *const u8, len: usize, context: *mut c_void, consume: Consume)
        -> i32;
    fn fp_decode(path: *const c_char, context: *mut c_void, consume: Consume) -> i32;
}

pub(super) fn extension(name: &str) -> Option<&str> {
    let ext = Path::new(name).extension()?.to_str()?;
    ["png", "jpg", "jpeg"]
        .iter()
        .any(|s| ext.eq_ignore_ascii_case(s))
        .then_some(ext)
}

// The panel already confirmed this exact path. Keep even a mixed-case suffix.
pub(super) fn target(path: &Path) -> PathBuf {
    let mut result = path.as_os_str().to_owned();
    let bytes = result.as_encoded_bytes();
    if !bytes.is_empty() && !bytes.to_ascii_lowercase().ends_with(b".webp") {
        result.push(if bytes.ends_with(b".") {
            "webp"
        } else {
            ".webp"
        });
    }
    result.into()
}

pub(super) fn serialized<T>(convert: impl FnOnce() -> T) -> T {
    static CONVERSION: Mutex<()> = Mutex::new(());
    let _guard = CONVERSION.lock().unwrap_or_else(|err| err.into_inner());
    convert()
}

#[derive(Default)]
pub(super) struct Encoder {
    lossless: bool,
    data: WebPData,
}

impl Encoder {
    pub(super) fn from_bytes(bytes: &[u8], ext: &str) -> Option<Self> {
        let mut enc = Self {
            lossless: ext.eq_ignore_ascii_case("png"),
            ..Default::default()
        };
        let status = unsafe {
            fp_decode_bytes(
                bytes.as_ptr(),
                bytes.len(),
                std::ptr::addr_of_mut!(enc).cast(),
                encode,
            )
        };
        (status == 0).then_some(enc)
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // Only successful encodes expose their owned WebPData.
        unsafe { slice::from_raw_parts(self.data.bytes, self.data.size) }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { WebPDataClear(&mut self.data) }
    }
}

// ImageIO owns both input buffers until this callback returns. The mux borrows
// them and the compressed image until assembly creates an independent buffer.
unsafe extern "C" fn encode(
    context: *mut c_void,
    rgba: *const u8,
    w: i32,
    h: i32,
    icc: *const u8,
    len: usize,
) -> i32 {
    let enc = &mut *context.cast::<Encoder>();
    let mut bytes = std::ptr::null_mut();
    let size = if enc.lossless {
        WebPEncodeLosslessRGBA(rgba, w, h, w * 4, &mut bytes)
    } else {
        WebPEncodeRGBA(rgba, w, h, w * 4, 90., &mut bytes)
    };
    if size == 0 {
        return 4;
    }
    enc.data = WebPData { bytes, size };
    if len == 0 {
        return 0;
    }
    let mux = WebPMuxNew();
    if mux.is_null() {
        return 4;
    }
    let profile = WebPData {
        bytes: icc,
        size: len,
    };
    let mut output = WebPData::default();
    use WebPMuxError::WEBP_MUX_OK;
    let ok = WebPMuxSetImage(mux, &enc.data, 0) == WEBP_MUX_OK
        && WebPMuxSetChunk(mux, c"ICCP".as_ptr(), &profile, 0) == WEBP_MUX_OK
        && WebPMuxAssemble(mux, &mut output) == WEBP_MUX_OK;
    WebPMuxDelete(mux);
    if !ok {
        return 4;
    }
    WebPDataClear(&mut enc.data);
    enc.data = output;
    0
}

// Codes shared with fp_decode and fp_export_failed. Zero denotes a general I/O failure.
pub(super) fn save(temp: &Temp, target: &Path, name: &str) -> Result<(), i32> {
    serialized(|| convert(temp, target, name))
}

fn convert(temp: &Temp, target: &Path, name: &str) -> Result<(), i32> {
    let ext = extension(name).ok_or(3)?;
    let path = CString::new(temp.0.as_os_str().as_encoded_bytes()).map_err(|_| 3)?;
    let mut enc = Encoder {
        lossless: ext.eq_ignore_ascii_case("png"),
        ..Default::default()
    };
    let status = unsafe { fp_decode(path.as_ptr(), std::ptr::addr_of_mut!(enc).cast(), encode) };
    if status != 0 {
        return Err(status);
    }
    let stage = temp.0.with_file_name("encoded.webp");
    let data = enc.bytes();
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&stage)
        .and_then(|mut file| file.write_all(data))
        .and_then(|_| publish(&stage, target))
        .map_err(|_| 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "C" fn inspect(
        context: *mut c_void,
        rgba: *const u8,
        w: i32,
        h: i32,
        _: *const u8,
        _: usize,
    ) -> i32 {
        if (w, h) != (2, 2) {
            return 1;
        }
        std::ptr::copy_nonoverlapping(rgba, context.cast(), 16);
        0
    }
    #[test]
    fn convert_fixtures() {
        for (name, source) in [
            ("a.PNG", include_bytes!("fixture.png").as_slice()),
            ("a.jpeg", include_bytes!("fixture.jpg")),
            ("p3.png", include_bytes!("p3.png")),
        ] {
            let temp = Temp::new().unwrap();
            fs::write(&temp.0, source).unwrap();
            let target = temp.0.with_extension("webp");
            save(&temp, &target, name).unwrap();
            let data = fs::read(&target).unwrap();
            assert_eq!(&data[..4], b"RIFF");
            assert_eq!(&data[8..12], b"WEBP");
            if name == "a.jpeg" {
                assert_eq!(&data[12..16], b"VP8 ");
            } else if name == "a.PNG" {
                assert_eq!(&data[12..16], b"VP8L");
            }
            assert_eq!(data.windows(4).any(|v| v == b"ICCP"), name == "p3.png");
            if name == "p3.png" {
                assert!(data.windows(4).any(|v| v == b"acsp"));
            }
            let path = CString::new(target.as_os_str().as_encoded_bytes()).unwrap();
            let mut pixels = [0u8; 16];
            assert_eq!(
                unsafe { fp_decode(path.as_ptr(), pixels.as_mut_ptr().cast(), inspect) },
                0
            );
            if name == "a.PNG" {
                assert_eq!(
                    pixels,
                    [255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 0, 0, 0, 0, 255, 255]
                );
            }
        }
    }
    #[test]
    fn rejects_large_or_invalid_without_publishing() {
        let temp = Temp::new().unwrap();
        let target = temp.0.with_extension("webp");
        for (input, error) in [
            (include_bytes!("large.png").as_slice(), 2),
            (b"bad", 3),
            (include_bytes!("animated.png"), 5),
        ] {
            fs::write(&temp.0, input).unwrap();
            assert_eq!(save(&temp, &target, "a.png"), Err(error));
            assert!(!target.exists());
        }
        fs::write(&target, b"old").unwrap();
        assert!(save(&temp, &target, "a.png").is_err());
        assert_eq!(fs::read(target).unwrap(), b"old");
    }

    #[test]
    fn unsupported_output_uses_srgb() {
        extern "C" {
            fn fp_check_webp_fallback() -> i32;
        }
        assert_eq!(unsafe { fp_check_webp_fallback() }, 1);
    }

    #[test]
    fn wide_profiles() {
        for (name, input) in [
            ("wide.png", include_bytes!("wide.png").as_slice()),
            ("unnamed.png", include_bytes!("unnamed.png")),
            ("indexed.png", include_bytes!("indexed.png")),
        ] {
            let temp = Temp::new().unwrap();
            fs::write(&temp.0, input).unwrap();
            let target = temp.0.with_extension("webp");
            save(&temp, &target, name).unwrap();
            assert!(
                fs::read(target).unwrap().windows(4).any(|v| v == b"ICCP"),
                "{name}"
            );
        }
    }

    #[test]
    fn exif_pixel_order() {
        unsafe extern "C" fn read_order(
            context: *mut c_void,
            rgba: *const u8,
            w: i32,
            h: i32,
            _: *const u8,
            _: usize,
        ) -> i32 {
            if w * h != 6 {
                return 1;
            }
            let order = &mut *context.cast::<[u8; 6]>();
            for (dst, pixel) in order
                .iter_mut()
                .zip(slice::from_raw_parts(rgba, 24).as_chunks::<4>().0)
            {
                // The fixture has six gray levels centered in bins of width 40.
                *dst = pixel[0] / 40;
            }
            0
        }
        let temp = Temp::new().unwrap();
        let path = CString::new(temp.0.as_os_str().as_encoded_bytes()).unwrap();
        let mut jpeg = *include_bytes!("rotated.jpg");
        // Low byte of the big-endian EXIF orientation SHORT in this fixture.
        assert_eq!(jpeg[49], 6);
        for (i, expected) in [
            [0, 1, 2, 3, 4, 5],
            [2, 1, 0, 5, 4, 3],
            [5, 4, 3, 2, 1, 0],
            [3, 4, 5, 0, 1, 2],
            [0, 3, 1, 4, 2, 5],
            [3, 0, 4, 1, 5, 2],
            [5, 2, 4, 1, 3, 0],
            [2, 5, 1, 4, 0, 3],
        ]
        .into_iter()
        .enumerate()
        {
            jpeg[49] = (i + 1) as u8;
            fs::write(&temp.0, jpeg).unwrap();
            let mut order = [0u8; 6];
            assert_eq!(
                unsafe { fp_decode(path.as_ptr(), order.as_mut_ptr().cast(), read_order) },
                0
            );
            assert_eq!(order, expected, "orientation {}", i + 1);
        }
    }

    #[test]
    fn rotates_jpeg() {
        let temp = Temp::new().unwrap();
        fs::write(&temp.0, include_bytes!("rotated.jpg")).unwrap();
        let target = temp.0.with_extension("webp");
        save(&temp, &target, "rotated.jpg").unwrap();
        let data = fs::read(target).unwrap();
        let (mut w, mut h) = (0, 0);
        assert_ne!(
            unsafe { WebPGetInfo(data.as_ptr(), data.len(), &mut w, &mut h) },
            0
        );
        assert_eq!((w, h), (2, 3));
        assert!(!data.windows(4).any(|v| v == b"EXIF"));
    }

    #[test]
    fn image_names() {
        extern "C" {
            fn fp_check_format_names() -> i32;
        }
        assert_eq!(unsafe { fp_check_format_names() }, 1);
        for (name, expected) in [
            ("icon.v2", "icon.v2.webp"),
            ("photo.WEBP", "photo.WEBP"),
            ("", ""),
            ("foo.", "foo.webp"),
            ("a.jpeg", "a.jpeg.webp"),
            ("a.b.png", "a.b.png.webp"),
        ] {
            assert_eq!(target(Path::new(name)), Path::new(expected));
        }
        for name in ["a.png", "a.PNG", "a.jpeg", "a.b.png", "a.JpG"] {
            assert!(extension(name).is_some());
        }
        for name in ["a", "a.zip", "a.pdf", "a.svg", ".png"] {
            assert_eq!(extension(name), None);
        }
    }

    #[test]
    fn conversions_do_not_overlap() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering::SeqCst},
            Barrier,
        };
        let start = Barrier::new(4);
        let active = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    serialized(|| {
                        assert_eq!(active.fetch_add(1, SeqCst), 0);
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        active.fetch_sub(1, SeqCst);
                    });
                });
            }
        });
    }
}
