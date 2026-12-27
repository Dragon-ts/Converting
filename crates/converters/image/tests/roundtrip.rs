use converting_core::Task;
use converting_image::{
    Resize, Tuning, available, convert, convert_resized, convert_with_tuning, thumbnail,
};
use std::{fs, io, process::Command};

#[test]
fn validates_resize_dimensions() -> io::Result<()> {
    assert_eq!(Resize::new(None, None)?, Resize::default());
    assert_eq!(Resize::percent(100)?, Resize::default());
    assert!(Resize::percent(0).is_err());
    assert!(Resize::percent(201).is_err());
    assert!(Resize::new(Some(1), Some(8192)).is_ok());
    for invalid in [0, 8193, u32::MAX] {
        for (width, height) in [(Some(invalid), None), (None, Some(invalid))] {
            assert_eq!(
                Resize::new(width, height).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
    Ok(())
}

fn png_dimensions(path: &std::path::Path) -> io::Result<(u32, u32, u8)> {
    use std::io::Read;

    let mut header = [0; 26];
    fs::File::open(path)?.read_exact(&mut header)?;
    assert_eq!(&header[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&header[12..16], b"IHDR");
    Ok((
        u32::from_be_bytes(header[16..20].try_into().unwrap()),
        u32::from_be_bytes(header[20..24].try_into().unwrap()),
        header[25],
    ))
}

#[test]
#[ignore = "requires FFmpeg on PATH with lavfi and PNG support"]
fn resized_png_and_thumbnail() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("converting image preview {}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = (|| {
        let source = dir.join("source.png");
        sample_png(&source, "testsrc2=size=640x480")?;
        let png = available()?
            .into_iter()
            .find(|p| p.extension == "png")
            .unwrap();
        let mut task = Task {
            cancellation: Default::default(),
            progress: &mut |_| {},
        };
        for (i, (width, height, expected)) in [
            (Some(100), Some(90), (100, 90)),
            (Some(100), None, (100, 75)),
            (None, Some(90), (120, 90)),
            (None, Some(1), (1, 1)),
            (Some(1), None, (1, 1)),
        ]
        .into_iter()
        .enumerate()
        {
            let output = dir.join(format!("resized-{i}.png"));
            convert_resized(
                &source,
                &output,
                png,
                Resize::new(width, height)?,
                &mut task,
            )?;
            let (w, h, _) = png_dimensions(&output)?;
            assert_eq!((w, h), expected);
        }
        assert_square_pixels(&dir.join("resized-0.png"))?;
        for profile in available()?
            .into_iter()
            .filter(|profile| matches!(profile.tuning(), Some(Tuning::LossyQuality { .. })))
        {
            let encode = |quality, task: &mut Task<'_>| -> io::Result<u64> {
                let path = dir.join(format!("quality-{quality}.{}", profile.extension));
                convert_with_tuning(
                    &source,
                    &path,
                    profile,
                    Resize::default(),
                    Some(quality),
                    task,
                )?;
                Ok(path.metadata()?.len())
            };
            let low = encode(15, &mut task)?;
            let high = encode(95, &mut task)?;
            assert!(low < high, "{}: low={low} high={high}", profile.label);
        }
        for (percent, expected) in [(35, (224, 168)), (100, (640, 480)), (125, (800, 600))] {
            let output = dir.join(format!("percent-{percent}.png"));
            convert_resized(&source, &output, png, Resize::percent(percent)?, &mut task)?;
            let (w, h, _) = png_dimensions(&output)?;
            assert_eq!((w, h), expected);
        }
        for (filter, resize, expected) in [
            (
                "testsrc2=size=2x2000",
                Resize::new(Some(8192), None)?,
                (8, 8000),
            ),
            (
                "testsrc2=size=2000x2",
                Resize::new(None, Some(8192))?,
                (8000, 8),
            ),
        ] {
            let extreme = dir.join(format!("extreme-{}.png", expected.0));
            sample_png(&extreme, filter)?;
            let output = dir.join(format!("bounded-{}.png", expected.0));
            convert_resized(&extreme, &output, png, resize, &mut task)?;
            let (w, h, _) = png_dimensions(&output)?;
            assert_eq!((w, h), expected);
        }
        let output = dir.join("thumbnail.png");
        thumbnail(&source, &output, &mut task)?;
        assert_eq!(png_dimensions(&output)?, (293, 220, 6));
        let small = dir.join("small.png");
        thumbnail(&dir.join("resized-0.png"), &small, &mut task)?;
        assert_eq!(png_dimensions(&small)?, (100, 90, 6));
        Ok(())
    })();
    let cleanup = fs::remove_dir_all(dir);
    result.and(cleanup)
}

fn assert_square_pixels(path: &std::path::Path) -> io::Result<()> {
    let png = fs::read(path)?;
    let mut chunks = &png[8..];
    while chunks.len() >= 12 {
        let len = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
        if &chunks[4..8] == b"pHYs" {
            assert_eq!(len, 9);
            assert_eq!(&chunks[8..12], &chunks[12..16]);
            break;
        }
        chunks = &chunks[len + 12..];
    }
    Ok(())
}

fn sample_png(source: &std::path::Path, filter: &str) -> io::Result<()> {
    assert!(
        Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                filter,
                "-frames:v",
                "1",
                "-c:v",
                "png",
                "-f",
                "image2",
            ])
            .arg(source)
            .status()?
            .success()
    );
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg on PATH with lavfi and PNG support"]
fn roundtrip_every_advertised_profile() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("converting 图片 {}", std::process::id()));
    fs::create_dir(&dir)?;
    let source = dir.join("sample.png");
    sample_png(&source, "testsrc2=size=64x48")?;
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
