use converting_core::Task;
use converting_video::{available, convert};
use std::{fs, io, process::Command};

#[test]
#[ignore = "requires FFmpeg on PATH with lavfi and PCM support"]
fn roundtrip_every_advertised_profile() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("converting 视频 {}", std::process::id()));
    fs::create_dir(&dir)?;
    let source = dir.join("source.mp4");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=1:size=320x240:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=1",
                "-c:v",
                "mpeg4",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&source)
            .status()?
            .success()
    );
    let profiles = available()?;
    if std::env::var_os("CONVERTING_REQUIRE_ALL").is_some() {
        assert_eq!(
            profiles.len(),
            include_str!("../profiles/video-formats.tsv")
                .lines()
                .count()
        );
    }
    let reference = *profiles
        .iter()
        .find(|p| p.extension == "mp4" && p.label.starts_with("MP4"))
        .ok_or_else(|| io::Error::other("missing MP4 reference profile"))?;
    let mut task = Task {
        cancellation: Default::default(),
        progress: &mut |_| {},
    };
    for (i, p) in profiles.iter().enumerate() {
        println!("{}", p.label);
        let file = dir.join(format!("{i}.{}", p.extension));
        let decoded = dir.join(format!("decoded-{i}.mp4"));
        convert(&source, &file, *p, &mut task)?;
        convert(&file, &decoded, reference, &mut task)?;
        assert!(decoded.metadata()?.len() > 8000);
        assert_eq!(
            convert(&file, &source, reference, &mut task)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
    }
    let bad = dir.join("bad.mp4");
    fs::write(&bad, b"not an mp4")?;
    let out = dir.join("bad.mp4.out.mp4");
    assert!(convert(&bad, &out, reference, &mut task).is_err());
    assert!(!out.exists());
    fs::remove_dir_all(dir)
}
