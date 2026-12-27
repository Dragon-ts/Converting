//! NCM 端到端测试：真实样例 + 本机 FFmpeg。默认忽略，需显式运行：
//! `cargo test -p converting-audio --test ncm_roundtrip -- --ignored`

use converting_core::Task;

fn sample() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/test.ncm")
}

fn temp_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("converting-ncm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
#[ignore = "需要 FFmpeg 与样例文件"]
fn ncm_extract_writes_lossless_flac_with_metadata() {
    if converting_audio::ncm::probe(&sample()).is_err() {
        panic!("样例文件不可用");
    }
    let dir = temp_dir();
    let output = dir.join("out.flac");
    let _ = std::fs::remove_file(&output);
    let mut progress = |_: u64| {};
    converting_audio::ncm_extract(
        &sample(),
        &output,
        &mut Task {
            cancellation: Default::default(),
            progress: &mut progress,
        },
    )
    .unwrap();
    let bytes = std::fs::read(&output).unwrap();
    assert_eq!(&bytes[..4], b"fLaC");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("title=贝贝"),
        "缺少标题标签（Vorbis Comment 键为小写）"
    );
    assert!(text.contains("artist=李荣浩"), "缺少歌手标签");
    assert!(text.contains("album=耳朵"), "缺少专辑标签");
    std::fs::remove_file(&output).unwrap();
}

#[test]
#[ignore = "需要 FFmpeg 与样例文件"]
fn ncm_reencode_to_mp3() {
    let dir = temp_dir();
    let output = dir.join("out.mp3");
    let _ = std::fs::remove_file(&output);
    let profile = converting_audio::available()
        .unwrap()
        .into_iter()
        .find(|p| p.extension == "mp3")
        .expect("需要 mp3 编码器");
    let mut progress = |_: u64| {};
    converting_audio::convert(
        &sample(),
        &output,
        profile,
        &mut Task {
            cancellation: Default::default(),
            progress: &mut progress,
        },
    )
    .unwrap();
    let bytes = std::fs::read(&output).unwrap();
    assert!(bytes.len() > 1024);
    assert!(&bytes[..3] == b"ID3" || bytes[0] == 0xFF, "输出不是 MP3");
    std::fs::remove_file(&output).unwrap();
}
