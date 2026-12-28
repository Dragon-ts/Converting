use converting_core::{Cancellation, Task};
use converting_image::{Profile, Resize};
use eframe::egui;
use std::{
    fs, io,
    path::PathBuf,
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

const DEBOUNCE: Duration = Duration::from_millis(350);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const SOURCE_CHECK_INTERVAL: Duration = Duration::from_secs(1);

type SourceStamp = (u64, Option<SystemTime>);

pub(crate) struct Request {
    pub source: PathBuf,
    pub profile: Profile,
    pub resize: Resize,
    pub level: Option<u8>,
}

impl PartialEq for Request {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.profile.label == other.profile.label
            && self.profile.extension == other.profile.extension
            && self.resize == other.resize
            && self.level == other.level
    }
}

pub(crate) struct Measurement {
    pub bytes: u64,
    pub thumbnail: Option<egui::TextureHandle>,
}

struct Encoded {
    bytes: u64,
    thumbnail: Option<egui::ColorImage>,
}

struct Worker {
    cancel: Cancellation,
    obsolete: bool,
    handle: JoinHandle<io::Result<Encoded>>,
}

#[derive(Default)]
pub(crate) struct ImagePreview {
    request: Option<Request>,
    source_stamp: Option<SourceStamp>,
    next_source_check: Option<Instant>,
    due: Option<Instant>,
    worker: Option<Worker>,
    pub result: Option<io::Result<Measurement>>,
}

impl ImagePreview {
    pub fn restart(&mut self) {
        if let Some(worker) = &mut self.worker {
            worker.obsolete = true;
            worker.cancel.cancel();
        }
        self.result = None;
        self.due = self.request.as_ref().map(|_| Instant::now() + DEBOUNCE);
    }

    pub fn update(&mut self, ctx: &egui::Context, request: Option<Request>) {
        if self.request != request {
            self.request = request;
            self.next_source_check = None;
            self.restart();
        }

        let finished = self.worker.as_ref().is_some_and(|w| w.handle.is_finished());
        let now = Instant::now();
        if let Some(request) = &self.request {
            if finished || self.next_source_check.is_none_or(|next| now >= next) {
                let stamp = request
                    .source
                    .metadata()
                    .ok()
                    .map(|m| (m.len(), m.modified().ok()));
                if self.source_stamp != stamp {
                    self.source_stamp = stamp;
                    self.restart();
                }
                self.next_source_check = Some(now + SOURCE_CHECK_INTERVAL);
            }
            if let Some(next) = self.next_source_check {
                ctx.request_repaint_after(next.saturating_duration_since(now));
            }
        }

        if finished {
            let worker = self.worker.take().unwrap();
            let result = worker.handle.join();
            if !worker.obsolete {
                self.result = Some(
                    result
                        .unwrap_or_else(|_| Err(io::Error::other("Image preview worker stopped")))
                        .map(|result| Measurement {
                            bytes: result.bytes,
                            thumbnail: result.thumbnail.map(|image| {
                                ctx.load_texture(
                                    "image-output-preview",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                )
                            }),
                        }),
                );
            }
        }

        // Keep at most one encoder alive, including while a cancelled one shuts down.
        if self.worker.is_none()
            && let Some(due) = self.due
        {
            let remaining = due.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                ctx.request_repaint_after(remaining);
            } else if let Some(request) = &self.request {
                let source = request.source.clone();
                let profile = request.profile;
                let resize = request.resize;
                let level = request.level;
                let cancel = Cancellation::default();
                let cancellation = cancel.clone();
                self.due = None;
                match thread::Builder::new()
                    .spawn(move || encode(source, profile, resize, level, cancellation))
                {
                    Ok(handle) => {
                        self.worker = Some(Worker {
                            cancel,
                            obsolete: false,
                            handle,
                        })
                    }
                    Err(error) => self.result = Some(Err(error)),
                }
            }
        }
        if self.worker.is_some() {
            ctx.request_repaint_after(POLL_INTERVAL);
        }
    }
}

impl Drop for ImagePreview {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.cancel.cancel();
            let _ = worker.handle.join();
        }
    }
}

fn encode(
    source: PathBuf,
    profile: Profile,
    resize: Resize,
    level: Option<u8>,
    cancellation: Cancellation,
) -> io::Result<Encoded> {
    let mut task = Task {
        cancellation,
        progress: &mut |_| {},
    };
    task.checkpoint()?;
    let work = tempfile::Builder::new()
        .prefix("converting-image-")
        .tempdir()?;
    let encoded = work.path().join(format!("output.{}", profile.extension));
    converting_image::convert_with_tuning(&source, &encoded, profile, resize, level, &mut task)?;
    let bytes = fs::metadata(&encoded)?.len();
    let thumbnail = work.path().join("thumbnail.png");
    let thumbnail = if converting_image::thumbnail(&encoded, &thumbnail, &mut task).is_ok() {
        image::open(thumbnail).ok().map(|image| {
            let rgba = image.into_rgba8();
            egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            )
        })
    } else {
        None
    };
    task.checkpoint()?;
    // Keep the measured size even if the thumbnail could not be decoded.
    Ok(Encoded { bytes, thumbnail })
}

pub(crate) fn parse_resize(dimensions: &[String; 2]) -> io::Result<Resize> {
    let parse = |value: &str| {
        let value = value.trim();
        if value.is_empty() {
            Ok(None)
        } else {
            value
                .parse::<u32>()
                .map(Some)
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
        }
    };
    Resize::new(parse(&dimensions[0])?, parse(&dimensions[1])?)
}

pub(crate) fn format_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    if bytes >= MIB {
        format!("{bytes} B  ·  {:.2} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{bytes} B  ·  {:.2} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_accept_blank_and_reject_invalid_text() {
        assert_eq!(
            parse_resize(&[" ".into(), "".into()]).unwrap(),
            Resize::default()
        );
        assert_eq!(
            parse_resize(&["640".into(), " ".into()]).unwrap(),
            Resize::new(Some(640), None).unwrap()
        );
        for invalid in ["0", "-1", "1.5", "8193", "word"] {
            assert!(
                parse_resize(&["400".into(), invalid.into()]).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    #[ignore = "requires FFmpeg on PATH with image codecs"]
    fn encoded_preview_matches_saved_output() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("input.png");
        image::RgbImage::from_fn(96, 60, |x, y| {
            image::Rgb([
                (x * 83 + y * 19) as u8,
                (x * 47 + y * 71) as u8,
                (x * 17 + y * 59) as u8,
            ])
        })
        .save(&source)?;
        let resize = Resize::new(Some(62), Some(42))?;
        let mut task = Task {
            cancellation: Default::default(),
            progress: &mut |_| {},
        };
        let profiles = converting_image::available()?;
        assert!(!profiles.is_empty());
        if std::env::var_os("CONVERTING_REQUIRE_ALL").is_some() {
            assert_eq!(
                profiles.len(),
                include_str!("../../../crates/converters/image/profiles/image-formats.tsv")
                    .lines()
                    .count()
            );
        }
        for (i, profile) in profiles.into_iter().enumerate() {
            let tuning = profile.tuning();
            let levels: &[Option<u8>] = match tuning {
                Some(converting_image::Tuning::LossyQuality { .. }) => &[None, Some(15), Some(95)],
                Some(converting_image::Tuning::PngCompression) => &[None, Some(0), Some(9)],
                None => &[None],
            };
            let mut sizes = Vec::new();
            let mut original_pixels = None;
            for (j, &level) in levels.iter().enumerate() {
                let result = encode(
                    source.clone(),
                    profile,
                    resize,
                    level,
                    Cancellation::default(),
                )?;
                let output = dir
                    .path()
                    .join(format!("saved-{i}-{j}.{}", profile.extension));
                converting_image::convert_with_tuning(
                    &source, &output, profile, resize, level, &mut task,
                )?;
                if matches!(tuning, Some(converting_image::Tuning::PngCompression)) {
                    let pixels = image::open(&output)?.into_rgba8();
                    if let Some(original) = &original_pixels {
                        assert_eq!(&pixels, original);
                    } else {
                        original_pixels = Some(pixels);
                    }
                }
                let saved = output.metadata()?.len();
                if matches!(tuning, Some(converting_image::Tuning::LossyQuality { .. })) {
                    // 部分 FFmpeg 构建（如 8.1.4 x86 SIMD）对同一输入的有损编码
                    // 在两次运行间会有尺寸波动，因此这里允许一定误差。
                    let (small, large) = (result.bytes.min(saved).max(1), result.bytes.max(saved));
                    assert!(
                        large <= small * 4,
                        "{}: preview={} saved={saved}",
                        profile.label,
                        result.bytes
                    );
                } else {
                    assert_eq!(result.bytes, saved, "{}", profile.label);
                }
                assert_eq!(
                    result.thumbnail.unwrap().size,
                    [62, 42],
                    "{}",
                    profile.label
                );
                sizes.push(result.bytes);
            }
            if let [_, low, high] = sizes.as_slice() {
                if matches!(tuning, Some(converting_image::Tuning::PngCompression)) {
                    assert!(high < low, "PNG: level 0={low}, level 9={high}");
                } else {
                    assert!(low < high, "{}: low={low} high={high}", profile.label);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn sizes_keep_exact_bytes() {
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1025), "1025 B  ·  1.00 KiB");
        assert_eq!(format_size(1048576), "1048576 B  ·  1.00 MiB");
    }
}
