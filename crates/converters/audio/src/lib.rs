use converting_core::Task;
use converting_ffmpeg::{Engine, supports};
use std::io;
use std::path::Path;

const FORMATS: &str = include_str!("../profiles/formats.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub label: &'static str,
    pub extension: &'static str,
    encoder: &'static str,
    muxer: &'static str,
    args: &'static str,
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

/// Decodes the first audio track to a temporary 44.1 kHz stereo PCM WAV for local preview.
///
/// The destination appears only after successful decoding and is meant to be removed by the caller.
pub fn preview_wav(input: &Path, output: &Path, task: &mut Task<'_>) -> io::Result<()> {
    converting_ffmpeg::convert(
        input,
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
    converting_ffmpeg::convert(
        input,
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
