use converting_core::Task;
use converting_image::{available, convert};
use std::{fs, io, process::Command};

#[test]
#[ignore = "requires FFmpeg on PATH with lavfi and PNG support"]
fn roundtrip_every_advertised_profile() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("converting 图片 {}", std::process::id()));
    fs::create_dir(&dir)?;
    let source = dir.join("sample.png");
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=64x48",
                "-frames:v",
                "1",
                "-c:v",
                "png",
                "-f",
                "image2",
            ])
            .arg(&source)
            .status()?
            .success()
    );
    let profiles = available()?;
    if std::env::var_os("CONVERTING_REQUIRE_ALL").is_some() {
        assert_eq!(
            profiles.len(),
            include_str!("../profiles/image-formats.tsv")
                .lines()
                .count()
        );
    }
    let png = *profiles.iter().find(|p| p.extension == "png").unwrap();
    let mut task = Task {
        cancellation: Default::default(),
        progress: &mut |_| {},
    };
    for (i, p) in profiles.iter().enumerate() {
        println!("{}", p.label);
        let file = dir.join(format!("{i}.{}", p.extension));
        let decoded = dir.join(format!("decoded-{i}.png"));
        convert(&source, &file, *p, &mut task)?;
        convert(&file, &decoded, png, &mut task)?;
        assert!(decoded.metadata()?.len() > 100);
        assert_eq!(
            convert(&file, &source, png, &mut task).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }
    let bad = dir.join("bad.png");
    fs::write(&bad, b"not a png")?;
    let out = dir.join("bad.out.png");
    assert!(convert(&bad, &out, png, &mut task).is_err());
    assert!(!out.exists());
    fs::remove_dir_all(dir)
}
