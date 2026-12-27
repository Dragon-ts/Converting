use converting_core::Task;
use converting_ffmpeg::{Engine, supports};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub mod ncm;

const FORMATS: &str = include_str!("../profiles/formats.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub label: &'static str,
    pub extension: &'static str,
    encoder: &'static str,
    muxer: &'static str,
    args: &'static str,
}

impl Profile {
    /// NCM 无损导出预设使用 `-c:a copy`，以此与重编码预设区分。
    pub fn is_ncm_native(self) -> bool {
        self.encoder == "copy"
    }
}

fn profiles() -> impl Iterator<Item = Profile> {
    FORMATS.lines().map(|line| {
        let mut fields = line.split('\t');
        let [_, label, extension, _, encoder, muxer, args] =
            std::array::from_fn(|_| fields.next().expect("missing formats.tsv field"));
        Profile {
            label,
            extension,
            encoder,
            muxer,
            args,
        }
    })
}

pub fn available() -> io::Result<Vec<Profile>> {
    let engine = Engine::locate()?;
    let encoders = engine.probe("-encoders")?;
    let muxers = engine.probe("-muxers")?;
    Ok(profiles()
        .filter(|p| supports(&encoders, 'A', p.encoder) && supports(&muxers, 'E', p.muxer))
        .collect())
}

/// `.ncm` 输入的预设：无损导出（按探测到的源格式）+ 常规重编码格式。
pub fn ncm_presets(input: &Path) -> io::Result<Vec<Profile>> {
    let mut presets = vec![ncm_native_profile(input)?];
    presets.extend(available()?);
    Ok(presets)
}

/// NCM 无损导出预设：音频流直接 `-c:a copy` 进源格式容器。
pub fn ncm_native_profile(input: &Path) -> io::Result<Profile> {
    let source = ncm::probe(input)?;
    let (extension, muxer) = ncm::container_of(source.format);
    let label = match extension {
        "flac" => "无损导出 FLAC",
        "ogg" => "无损导出 OGG",
        "m4a" => "无损导出 M4A",
        "wav" => "无损导出 WAV",
        _ => "无损导出 MP3",
    };
    Ok(Profile {
        label,
        extension,
        encoder: "copy",
        muxer,
        args: "",
    })
}

fn is_ncm(input: &Path) -> bool {
    input
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ncm"))
}

/// 把 NCM 音频流解密到 `output` 旁边的临时文件，供 FFmpeg 读取。
fn ncm_decrypt_temp(input: &Path, output: &Path, task: &mut Task<'_>) -> io::Result<TempFile> {
    let source = ncm::probe(input)?;
    let (extension, _) = ncm::container_of(source.format);
    let temp = TempFile::create(output, extension)?;
    ncm::decrypt_audio(input, &source, &temp.0, task)?;
    Ok(temp)
}

/// Decodes the first audio track to a temporary 44.1 kHz stereo PCM WAV for local preview.
///
/// The destination appears only after successful decoding and is meant to be removed by the caller.
pub fn preview_wav(input: &Path, output: &Path, task: &mut Task<'_>) -> io::Result<()> {
    let decrypted = if is_ncm(input) {
        Some(ncm_decrypt_temp(input, output, task)?)
    } else {
        None
    };
    let source = decrypted.as_ref().map(|t| t.0.as_path()).unwrap_or(input);
    converting_ffmpeg::convert(
        source,
        output,
        &[
            "-map",
            "0:a:0",
            "-vn",
            "-sn",
            "-dn",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-ac",
            "2",
            "-ar",
            "44100",
            "-c:a",
            "pcm_s16le",
        ],
        "",
        "wav",
        "预览",
        task,
    )
}

/// Reports cumulative encoded bytes. The destination appears only after successful encoding.
pub fn convert(
    input: &Path,
    output: &Path,
    profile: Profile,
    task: &mut Task<'_>,
) -> io::Result<()> {
    let decrypted = if is_ncm(input) {
        Some(ncm_decrypt_temp(input, output, task)?)
    } else {
        None
    };
    let source = decrypted.as_ref().map(|t| t.0.as_path()).unwrap_or(input);
    converting_ffmpeg::convert(
        source,
        output,
        &[
            "-map",
            "0:a:0",
            "-vn",
            "-sn",
            "-dn",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-c:a",
            profile.encoder,
        ],
        profile.args,
        profile.muxer,
        "音频",
        task,
    )
}

/// NCM 无损导出：解密音频流后直接封进源格式容器，音频数据不经重编码。
/// 写入标题/歌手/专辑标签；MP3、FLAC、M4A 额外嵌入封面。
pub fn ncm_extract(input: &Path, output: &Path, task: &mut Task<'_>) -> io::Result<()> {
    let source = ncm::probe(input)?;
    let (_, muxer) = ncm::container_of(source.format);
    let extension = muxer_alias(muxer);
    let temp = TempFile::create(output, extension)?;
    ncm::decrypt_audio(input, &source, &temp.0, task)?;

    let mut inputs: Vec<&Path> = vec![&temp.0];
    let mut stream: Vec<&str> = vec![
        "-map",
        "0:a:0",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
        "-c:a",
        "copy",
    ];
    let mut owned: Vec<String> = Vec::new();
    for (key, value) in [
        ("title", &source.info.title),
        ("artist", &source.info.artist_line()),
        ("album", &source.info.album),
    ] {
        if !value.is_empty() {
            owned.push(format!("{key}={value}"));
        }
    }
    for entry in &owned {
        stream.push("-metadata");
        stream.push(entry);
    }
    let cover = ncm::write_cover(input, &source, output)?;
    if let Some((file, _)) = &cover
        && matches!(muxer, "mp3" | "flac" | "ipod")
    {
        inputs.push(&file.0);
        stream.extend([
            "-map",
            "1:v:0",
            "-c:v",
            "copy",
            "-disposition:v:0",
            "attached_pic",
        ]);
    }
    converting_ffmpeg::convert_multi(&inputs, output, &stream, "", muxer, "音频", task)
}

/// M4A 的 muxer 别名是 ipod，临时文件扩展名仍用 m4a。
fn muxer_alias(muxer: &str) -> &'static str {
    match muxer {
        "ipod" => "m4a",
        other => match other {
            "flac" => "flac",
            "ogg" => "ogg",
            "wav" => "wav",
            _ => "mp3",
        },
    }
}

/// 临时文件守卫：构造时即创建，`Drop` 时自动删除。
pub(crate) struct TempFile(pub(crate) PathBuf);

impl TempFile {
    /// 在 `model` 所在目录创建 `.converting-{pid}-{id}.{suffix}` 临时文件。
    pub(crate) fn create(model: &Path, suffix: &str) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = model.parent().unwrap_or_else(|| Path::new("."));
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(".converting-{}-{id}.{suffix}", std::process::id()));
            match File::create_new(&path) {
                Ok(_) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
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
            "converting-audio-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn reads_profiles() {
        assert!(profiles().any(|p| p.extension == "mp3" && p.muxer == "mp3"));
        assert_eq!(profiles().count(), FORMATS.lines().count());
    }

    #[test]
    fn empty_input_and_cancellation_do_not_publish() {
        let input = temp_file("input");
        let output = temp_file("output.mp3");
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
