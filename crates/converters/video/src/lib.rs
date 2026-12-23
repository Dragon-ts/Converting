use converting_core::Task;
use converting_ffmpeg::{Engine, supports};
use std::io;
use std::path::Path;

const FORMATS: &str = include_str!("../profiles/video-formats.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub label: &'static str,
    pub extension: &'static str,
    video_encoder: &'static str,
    audio_encoder: &'static str,
    muxer: &'static str,
    args: &'static str,
}

fn profiles() -> impl Iterator<Item = Profile> {
    FORMATS.lines().map(|line| {
        let mut fields = line.split('\t');
        let [
            _,
            label,
            extension,
            _,
            video_encoder,
            audio_encoder,
            muxer,
            args,
        ] = std::array::from_fn(|_| fields.next().expect("missing video formats.tsv field"));
        Profile {
            label,
            extension,
            video_encoder,
            audio_encoder,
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
        .filter(|p| {
            supports(&encoders, 'V', p.video_encoder)
                && supports(&encoders, 'A', p.audio_encoder)
                && supports(&muxers, 'E', p.muxer)
        })
        .collect())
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
            "0:v:0",
            "-map",
            "0:a:0?",
            "-sn",
            "-dn",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-c:v",
            profile.video_encoder,
            "-c:a",
            profile.audio_encoder,
        ],
        profile.args,
        profile.muxer,
        "视频",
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
            "converting-video-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn reads_profiles() {
        assert!(profiles().any(|p| p.extension == "mp4" && p.video_encoder == "libx264"));
        assert_eq!(profiles().count(), FORMATS.lines().count());
    }

    #[test]
    fn empty_input_and_cancellation_do_not_publish() {
        let input = temp_file("input");
        let output = temp_file("output.mp4");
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
