use converting_audio::{available, convert};
use converting_core::Task;
use std::{fs, io, process::Command};

#[test]
#[ignore = "requires FFmpeg on PATH with lavfi and PCM support"]
fn roundtrip_every_advertised_profile() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("converting 音频 {}", std::process::id()));
    fs::create_dir(&dir)?;
    let source = dir.join("tone.wav");
    assert!(
        Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"])
            .arg(&source)
            .status()?
            .success()
    );
    let profiles = available()?;
    if std::env::var_os("CONVERTING_REQUIRE_ALL").is_some() {
        assert_eq!(
            profiles.len(),
            include_str!("../profiles/formats.tsv").lines().count()
        );
    }
    let wav = *profiles.iter().find(|p| p.extension == "wav").unwrap();
    let mut task = Task {
        cancellation: Default::default(),
        progress: &mut |_| {},
    };
    for (i, p) in profiles.iter().enumerate() {
        println!("{}", p.label);
        let file = dir.join(format!("{i}.{}", p.extension));
        let decoded = dir.join(format!("decoded-{i}.wav"));
        convert(&source, &file, *p, &mut task)?;
        convert(&file, &decoded, wav, &mut task)?;
        assert!(decoded.metadata()?.len() > 8000);
        assert_eq!(
            convert(&file, &source, wav, &mut task).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }
    let bad = dir.join("bad.mp3");
    fs::write(&bad, b"not an mp3")?;
    let out = dir.join("bad.wav");
    assert!(convert(&bad, &out, wav, &mut task).is_err());
    assert!(!out.exists());
    fs::remove_dir_all(dir)
}
