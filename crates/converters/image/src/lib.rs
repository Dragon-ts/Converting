use converting_core::Task;
use converting_ffmpeg::{Engine, supports};
use std::io;
use std::path::Path;

const FORMATS: &str = include_str!("../profiles/image-formats.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub label: &'static str,
    pub extension: &'static str,
    encoder: &'static str,
    muxer: &'static str,
    args: &'static str,
}

#[derive(Clone, Copy)]
pub enum Tuning {
    LossyQuality { default: u8 },
    PngCompression,
}

impl Tuning {
    pub fn default_level(self) -> u8 {
        match self {
            Self::LossyQuality { default } => default,
            Self::PngCompression => 6,
        }
    }

    pub fn range(self) -> std::ops::RangeInclusive<u8> {
        match self {
            Self::LossyQuality { .. } => 1..=100,
            Self::PngCompression => 0..=9,
        }
    }
}

impl Profile {
    pub fn tuning(self) -> Option<Tuning> {
        match self.encoder {
            "mjpeg" => Some(Tuning::LossyQuality { default: 100 }),
            "libwebp" => Some(Tuning::LossyQuality { default: 85 }),
            "png" => Some(Tuning::PngCompression),
            _ => None,
        }
    }

    fn tuned_args(self, level: u8) -> io::Result<String> {
        if !self
            .tuning()
            .is_some_and(|tuning| tuning.range().contains(&level))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "图片格式不支持此编码等级",
            ));
        }
        let level = u32::from(level);
        let (flag, value) = match self.encoder {
            // JPEG uses a quantizer: lower is better, with 2 matching the existing preset.
            "mjpeg" => ("-q:v", 31 - ((level - 1) * 29 + 49) / 99),
            "libwebp" => ("-quality", level),
            "png" => ("-compression_level", level),
            _ => unreachable!("validated tunable encoder"),
        };
        let value = value.to_string();
        let mut args: Vec<_> = self.args.split_ascii_whitespace().collect();
        let existing = args
            .iter()
            .position(|arg| *arg == flag)
            .and_then(|i| args.get_mut(i + 1));
        if let Some(existing) = existing {
            *existing = &value;
        } else {
            args.extend([flag, &value]);
        }
        Ok(args.join(" "))
    }
}

const MAX_SIDE: u32 = 8192;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resize(ResizeMode);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ResizeMode {
    #[default]
    Original,
    Pixels(Option<u32>, Option<u32>),
    Percent(u32),
}

impl Resize {
    /// Validates supplied sides. With one side omitted, preserves aspect ratio
    /// and reduces the requested side if needed to keep the other side bounded.
    pub fn new(width: Option<u32>, height: Option<u32>) -> io::Result<Self> {
        if [width, height]
            .into_iter()
            .flatten()
            .any(|side| !(1..=MAX_SIDE).contains(&side))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "图片尺寸必须在 1 到 8192 之间",
            ));
        }
        if width.is_none() && height.is_none() {
            Ok(Self::default())
        } else {
            Ok(Self(ResizeMode::Pixels(width, height)))
        }
    }

    /// Scales both sides by the same percentage, subject to the maximum long edge.
    /// 100% leaves the original dimensions unchanged.
    pub fn percent(percent: u32) -> io::Result<Self> {
        match percent {
            100 => Ok(Self::default()),
            1..=200 => Ok(Self(ResizeMode::Percent(percent))),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "缩放比例必须在 1% 到 200% 之间",
            )),
        }
    }

    fn filter(self) -> Option<String> {
        match self.0 {
            ResizeMode::Original | ResizeMode::Pixels(None, None) => None,
            ResizeMode::Percent(percent) => {
                let factor = format!("min({percent}/100,{MAX_SIDE}/max(iw,ih))");
                Some(format!(
                    "scale='max(1,round(iw*{factor}))':'max(1,round(ih*{factor}))',setsar=1"
                ))
            }
            ResizeMode::Pixels(Some(w), Some(h)) => Some(format!("scale={w}:{h},setsar=1")),
            // Use FFmpeg's -1 auto-sizing except when the derived side
            // would round to zero or exceed the limit.
            ResizeMode::Pixels(Some(w), None) => Some(format!(
                "scale='max(1,min({w},floor({MAX_SIDE}*a)))':'if(lt(ow/a,0.5),1,if(gt(ow/a,{MAX_SIDE}),{MAX_SIDE},-1))',setsar=1"
            )),
            ResizeMode::Pixels(None, Some(h)) => Some(format!(
                "scale='if(lt(oh*a,0.5),1,if(gt(oh*a,{MAX_SIDE}),{MAX_SIDE},-1))':'max(1,min({h},floor({MAX_SIDE}/a)))',setsar=1"
            )),
        }
    }
}

fn profiles() -> impl Iterator<Item = Profile> {
    FORMATS.lines().map(|line| {
        let mut fields = line.split('\t');
        let [_, label, extension, _, encoder, muxer, args] =
            std::array::from_fn(|_| fields.next().expect("missing image-formats.tsv field"));
        Profile {
            label,
            extension,
            encoder,
            muxer,
            args: if args == "-" { "" } else { args },
        }
    })
}

pub fn available() -> io::Result<Vec<Profile>> {
    let engine = Engine::locate()?;
    let encoders = engine.probe("-encoders")?;
    let muxers = engine.probe("-muxers")?;
    Ok(profiles()
        .filter(|p| supports(&encoders, 'V', p.encoder) && supports(&muxers, 'E', p.muxer))
        .collect())
}

/// Converts the first frame of an image and reports cumulative encoded bytes.
/// The destination appears only after successful encoding.
pub fn convert(
    input: &Path,
    output: &Path,
    profile: Profile,
    task: &mut Task<'_>,
) -> io::Result<()> {
    convert_resized(input, output, profile, Resize::default(), task)
}

/// Converts the first frame, applying the requested resize before encoding.
pub fn convert_resized(
    input: &Path,
    output: &Path,
    profile: Profile,
    resize: Resize,
    task: &mut Task<'_>,
) -> io::Result<()> {
    convert_with_tuning(input, output, profile, resize, None, task)
}

/// Optionally adjusts lossy quality or lossless PNG compression, depending on the profile.
pub fn convert_with_tuning(
    input: &Path,
    output: &Path,
    profile: Profile,
    resize: Resize,
    level: Option<u8>,
    task: &mut Task<'_>,
) -> io::Result<()> {
    let args = level.map(|value| profile.tuned_args(value)).transpose()?;
    convert_frame(
        input,
        output,
        profile,
        resize.filter().as_deref(),
        args.as_deref().unwrap_or(profile.args),
        task,
    )
}

/// Writes the first frame as an RGBA PNG fitting within 320 × 220 without upscaling.
pub fn thumbnail(input: &Path, output: &Path, task: &mut Task<'_>) -> io::Result<()> {
    let png = profiles()
        .find(|p| p.extension == "png")
        .expect("missing PNG profile");
    convert_frame(
        input,
        output,
        png,
        Some(
            "scale='max(1,round(iw*min(1,min(320/iw,220/ih))))':'max(1,round(ih*min(1,min(320/iw,220/ih))))',format=rgba",
        ),
        png.args,
        task,
    )
}

fn convert_frame(
    input: &Path,
    output: &Path,
    profile: Profile,
    filter: Option<&str>,
    extra_args: &str,
    task: &mut Task<'_>,
) -> io::Result<()> {
    let mut args = vec![
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-sn",
        "-dn",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
        "-c:v",
        profile.encoder,
    ];
    if let Some(filter) = filter {
        args.extend(["-vf", filter]);
    }
    converting_ffmpeg::convert(
        input,
        output,
        &args,
        extra_args,
        profile.muxer,
        "图片",
        task,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::io::ErrorKind;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_file(name: &str) -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        env::temp_dir().join(format!(
            "converting-image-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn reads_profiles() {
        assert!(profiles().any(|p| p.extension == "png" && p.muxer == "image2"));
        assert!(profiles().any(|p| p.extension == "webp" && p.encoder == "libwebp"));
        assert_eq!(profiles().count(), FORMATS.lines().count());
        assert!(profiles().any(|p| p.extension == "bmp" && p.args.is_empty()));
    }

    #[test]
    fn empty_input_and_cancellation_do_not_publish() {
        let input = temp_file("input");
        let output = temp_file("output.png");
        fs::write(&input, b"").unwrap();
        let mut task = Task {
            cancellation: Default::default(),
            progress: &mut |_| {},
        };
        let profile = profiles().next().unwrap();
        assert_eq!(
            convert(&input, &output, profile, &mut task)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
        task.cancellation.cancel();
        fs::write(&input, b"input").unwrap();
        assert_eq!(
            convert(&input, &output, profile, &mut task)
                .unwrap_err()
                .kind(),
            ErrorKind::Interrupted
        );
        assert!(!output.exists());
        fs::remove_file(input).unwrap();
    }

    #[test]
    fn existing_destination_is_preserved() {
        let input = temp_file("source");
        let output = temp_file("existing");
        fs::write(&input, b"input").unwrap();
        fs::write(&output, b"original").unwrap();
        let mut task = Task {
            cancellation: Default::default(),
            progress: &mut |_| {},
        };
        let profile = profiles().next().unwrap();
        let error = convert(&input, &output, profile, &mut task).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&output).unwrap(), b"original");
        fs::remove_file(input).unwrap();
        fs::remove_file(output).unwrap();
    }
}
