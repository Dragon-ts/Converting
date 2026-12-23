use converting_core::Task;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use std::{env, fs, thread};

const FORMATS: &str = include_str!("../profiles/formats.tsv");
// Only self-contained containers and elementary streams; no playlists or image sequences.
const DEMUXERS: &str = concat!(
    "aac,ac3,eac3,aiff,amr,ape,asf,au,avi,caf,dts,flac,flv,matroska,webm,",
    "mov,mp4,m4a,3gp,3g2,mj2,mp3,mpeg,mpegts,ogg,oma,tta,w64,wav,wv,",
    "mpc,mpc8,dsf,dsdiff,tak,alac,ac4,rm,loas,sox,opus,spdif,mka,mlp,truehd"
);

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

fn executable() -> io::Result<PathBuf> {
    if let Some(value) = env::var_os("CONVERTING_FFMPEG") {
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "CONVERTING_FFMPEG 必须是绝对路径",
            ));
        }
        return Ok(path);
    }
    if let Some(bin) = env::current_exe()?.parent() {
        let bundled = bin
            .join("media")
            .join(format!("ffmpeg{}", env::consts::EXE_SUFFIX));
        if bundled.is_file() {
            return Ok(bundled);
        }
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = env::split_paths(&path).filter(|dir| dir.is_absolute());
    #[cfg(target_os = "macos")]
    let dirs = dirs.chain([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    dirs.map(|dir| {
        dir.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        })
    })
    .find(|file| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        file.is_file()
    })
    .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "未找到 FFmpeg"))
}

fn command(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.stdin(Stdio::null()).args(["-hide_banner", "-nostdin"]);
    cmd
}

fn probe(path: &Path, option: &str) -> io::Result<String> {
    let result = command(path).arg(option).output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!("FFmpeg {option} 失败")));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

fn supports(list: &str, flag: char, name: &str) -> bool {
    list.lines().any(|line| {
        let mut fields = line.split_ascii_whitespace();
        fields.next().is_some_and(|flags| flags.contains(flag))
            && fields
                .next()
                .is_some_and(|names| names.split(',').any(|n| n == name))
    })
}

pub fn available() -> io::Result<Vec<Profile>> {
    let path = executable()?;
    let encoders = probe(&path, "-encoders")?;
    let muxers = probe(&path, "-muxers")?;
    Ok(profiles()
        .filter(|p| supports(&encoders, 'A', p.encoder) && supports(&muxers, 'E', p.muxer))
        .collect())
}

struct Temporary(PathBuf);

impl Temporary {
    fn create(output: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                output.with_file_name(format!(".converting-{}-{id}.tmp", std::process::id()));
            if path == output {
                continue;
            }
            match fs::File::create_new(&path) {
                Ok(_) => return Ok(Self(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Reports cumulative encoded bytes. The destination appears only after successful encoding.
pub fn convert(
    input: &Path,
    output: &Path,
    profile: Profile,
    task: &mut Task<'_>,
) -> io::Result<()> {
    task.checkpoint()?;
    let input = std::path::absolute(input)?;
    let output = std::path::absolute(output)?;
    let meta = input.metadata()?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "输入不是非空媒体文件",
        ));
    }
    if output.try_exists()? {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let mut cmd = command(&executable()?);
    let temp = Temporary::create(&output)?;
    cmd.args([
        "-loglevel",
        "error",
        "-xerror",
        "-abort_on",
        "empty_output",
        "-y",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        DEMUXERS,
        "-i",
    ])
    .arg(input)
    .args([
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
    ])
    .args(profile.args.split_ascii_whitespace())
    .args(["-f", profile.muxer])
    .arg(&temp.0)
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    run(&mut cmd, &temp.0, task)?;
    task.checkpoint()?;
    fs::hard_link(&temp.0, output)
}

fn run(cmd: &mut Command, temp: &Path, task: &mut Task<'_>) -> io::Result<()> {
    let mut child = Running(cmd.spawn()?);
    let mut reported = 0;
    loop {
        task.checkpoint()?;
        let status = child.0.try_wait()?;
        if status.is_some_and(|s| !s.success()) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "FFmpeg 音频转换失败",
            ));
        }
        let bytes = temp.metadata()?.len();
        if bytes > reported {
            (task.progress)(bytes);
            reported = bytes;
            task.checkpoint()?;
        }
        if status.is_some() {
            if bytes == 0 {
                return Err(io::Error::new(ErrorKind::InvalidData, "音频输出为空"));
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_audio_encoders_and_muxer_aliases() {
        assert!(supports(" A....D aac AAC", 'A', "aac"));
        assert!(!supports(" V..... aac\n A..... aac_fixed", 'A', "aac"));
        assert!(supports("  E  mp4,ipod", 'E', "ipod"));
        assert!(!supports(" D  wav", 'E', "wav"));
        assert!(profiles().any(|p| p.extension == "mp3" && p.muxer == "mp3"));
    }

    #[test]
    fn empty_input_and_cancellation_do_not_publish() {
        let input = Temporary::create(&env::temp_dir().join("input")).unwrap();
        let output = input.0.with_extension("mp3");
        let mut task = Task {
            cancellation: Default::default(),
            progress: &mut |_| {},
        };
        let profile = profiles().next().unwrap();
        assert_eq!(
            convert(&input.0, &output, profile, &mut task)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
        task.cancellation.cancel();
        assert_eq!(
            convert(&input.0, &output, profile, &mut task)
                .unwrap_err()
                .kind(),
            ErrorKind::Interrupted
        );
        assert!(!output.exists());
    }

    #[test]
    fn existing_destination_is_preserved() {
        let input = Temporary::create(&env::temp_dir().join("input")).unwrap();
        let output = Temporary::create(&input.0).unwrap();
        fs::write(&input.0, b"input").unwrap();
        fs::write(&output.0, b"original").unwrap();
        let mut task = Task {
            cancellation: Default::default(),
            progress: &mut |_| {},
        };
        let profile = profiles().next().unwrap();
        let error = convert(&input.0, &output.0, profile, &mut task).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&output.0).unwrap(), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn cancels_running_encoder_after_progress_and_cleans_up() {
        let temp = Temporary::create(&env::temp_dir().join("output")).unwrap();
        let path = temp.0.clone();
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "printf abc > \"$1\"; exec sleep 5", "sh"])
            .arg(&path);
        let cancellation = converting_core::Cancellation::default();
        let mut task = Task {
            cancellation: cancellation.clone(),
            progress: &mut |bytes| {
                assert_eq!(bytes, 3);
                cancellation.cancel();
            },
        };
        assert_eq!(
            run(&mut cmd, &path, &mut task).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        drop(temp);
        assert!(!path.exists());
    }
}
