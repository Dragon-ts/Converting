use converting_core::{Cancellation, Task};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

static FILES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    DecodeFailed,
    AudioUnavailable,
    PlaybackFailed,
}

enum Stage {
    Idle,
    Loading {
        cancel: Cancellation,
        handle: JoinHandle<io::Result<PreviewFile>>,
    },
    Ready,
    Failed,
}

struct PreviewFile(PathBuf);

impl Drop for PreviewFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Playback {
    // The player must be dropped before the device sink to close the source file first.
    player: Player,
    _sink: MixerDeviceSink,
}

pub struct AudioPreview {
    source: Option<PathBuf>,
    stage: Stage,
    file: Option<PreviewFile>,
    decoder: Option<Decoder<File>>,
    playback: Option<Playback>,
    position: Duration,
    duration: Duration,
    finished: bool,
    issue: Option<Issue>,
    detail: Option<String>,
}

impl Default for AudioPreview {
    fn default() -> Self {
        Self {
            source: None,
            stage: Stage::Idle,
            file: None,
            decoder: None,
            playback: None,
            position: Duration::ZERO,
            duration: Duration::ZERO,
            finished: false,
            issue: None,
            detail: None,
        }
    }
}

impl AudioPreview {
    pub fn sync_source(&mut self, source: Option<&Path>) {
        if self.source.as_deref() == source {
            return;
        }
        self.reset();
        let Some(source) = source else { return };
        self.source = Some(source.to_path_buf());
        let cancel = Cancellation::default();
        let worker_cancel = cancel.clone();
        let input = source.to_path_buf();
        let handle = thread::spawn(move || decode(&input, worker_cancel));
        self.stage = Stage::Loading { cancel, handle };
    }

    /// Cancels the current source and any playback. A later `sync_source` call will reload it.
    pub fn reset(&mut self) {
        self.playback = None;
        self.decoder = None;
        self.file = None;
        self.source = None;
        self.position = Duration::ZERO;
        self.duration = Duration::ZERO;
        self.finished = false;
        self.issue = None;
        self.detail = None;
        if let Stage::Loading { cancel, handle } = std::mem::replace(&mut self.stage, Stage::Idle) {
            cancel.cancel();
            let _ = handle.join();
        } else {
            self.stage = Stage::Idle;
        }
    }

    pub fn pause(&mut self) {
        if let Some(playback) = &self.playback {
            playback.player.pause();
        }
    }

    pub fn toggle(&mut self) {
        if !self.is_ready() {
            return;
        }
        self.issue = None;
        self.detail = None;
        let at_end = self.duration > Duration::ZERO
            && (self.finished || (self.playback.is_none() && self.position >= self.duration));
        if at_end {
            self.finished = false;
            self.position = Duration::ZERO;
            self.start_playback(true);
            return;
        }
        if let Some(playback) = &self.playback {
            if playback.player.is_paused() {
                playback.player.play();
            } else {
                playback.player.pause();
            }
        } else {
            self.start_playback(true);
        }
    }

    fn start_playback(&mut self, auto_play: bool) {
        let mut sink = match DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => sink,
            Err(err) => {
                self.issue = Some(Issue::AudioUnavailable);
                self.detail = Some(err.to_string());
                return;
            }
        };
        sink.log_on_drop(false);
        let player = Player::connect_new(sink.mixer());
        let decoder = if let Some(decoder) = self.decoder.take() {
            decoder
        } else {
            let Some(file) = &self.file else {
                self.issue = Some(Issue::PlaybackFailed);
                self.detail = Some("Preview cache is unavailable".into());
                return;
            };
            match File::open(&file.0)
                .map_err(|err| err.to_string())
                .and_then(|file| Decoder::new_wav(file).map_err(|err| err.to_string()))
            {
                Ok(decoder) => decoder,
                Err(err) => {
                    self.issue = Some(Issue::PlaybackFailed);
                    self.detail = Some(err);
                    return;
                }
            }
        };
        player.pause();
        player.append(decoder);
        let start = self.position;
        if start > Duration::ZERO {
            if let Err(err) = player.try_seek(start) {
                player.stop();
                self.issue = Some(Issue::PlaybackFailed);
                self.detail = Some(err.to_string());
                return;
            }
        }
        if auto_play {
            player.play();
        }
        self.finished = false;
        self.position = start;
        self.playback = Some(Playback {
            player,
            _sink: sink,
        });
    }

    pub fn seek(&mut self, target: Duration) {
        if !self.is_ready() {
            return;
        }
        let target = target.min(self.duration);
        self.issue = None;
        self.detail = None;
        if self.duration > Duration::ZERO && target >= self.duration {
            if let Some(playback) = self.playback.take() {
                playback.player.stop();
            }
            self.finished = true;
            self.position = self.duration;
            return;
        }
        self.finished = false;
        self.position = target;
        if let Some(playback) = &self.playback {
            if let Err(err) = playback.player.try_seek(target) {
                self.issue = Some(Issue::PlaybackFailed);
                self.detail = Some(err.to_string());
            }
        }
    }

    pub fn tick(&mut self) {
        self.poll_decode();
        let Some(playback) = &self.playback else {
            return;
        };
        if playback.player.empty() {
            self.playback = None;
            self.finished = true;
            self.position = self.duration;
        } else {
            self.position = playback.player.get_pos().min(self.duration);
        }
    }

    fn poll_decode(&mut self) {
        let finished = match &self.stage {
            Stage::Loading { handle, .. } => handle.is_finished(),
            _ => return,
        };
        if !finished {
            return;
        }
        let Stage::Loading { handle, .. } = std::mem::replace(&mut self.stage, Stage::Idle) else {
            unreachable!();
        };
        match handle.join() {
            Ok(Ok(file)) => self.prepare(file),
            Ok(Err(err)) if err.kind() == io::ErrorKind::Interrupted => {
                self.stage = Stage::Failed;
                self.issue = Some(Issue::DecodeFailed);
                self.detail = Some(err.to_string());
            }
            Ok(Err(err)) => {
                self.stage = Stage::Failed;
                self.issue = Some(Issue::DecodeFailed);
                self.detail = Some(err.to_string());
            }
            Err(_) => {
                self.stage = Stage::Failed;
                self.issue = Some(Issue::DecodeFailed);
                self.detail = Some("Preview decoder stopped".into());
            }
        }
    }

    fn prepare(&mut self, file: PreviewFile) {
        let decoder = File::open(&file.0)
            .map_err(|err| err.to_string())
            .and_then(|file| Decoder::new_wav(file).map_err(|err| err.to_string()));
        match decoder {
            Ok(decoder) => {
                self.duration = decoder.total_duration().unwrap_or(Duration::ZERO);
                self.file = Some(file);
                self.decoder = Some(decoder);
                self.stage = Stage::Ready;
            }
            Err(err) => {
                self.stage = Stage::Failed;
                self.issue = Some(Issue::DecodeFailed);
                self.detail = Some(err);
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.stage, Stage::Loading { .. })
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.stage, Stage::Ready)
    }

    pub fn is_playing(&self) -> bool {
        self.playback
            .as_ref()
            .is_some_and(|playback| !playback.player.is_paused())
    }

    pub fn needs_repaint(&self) -> bool {
        self.is_loading() || self.is_playing()
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }

    pub fn issue(&self) -> Option<Issue> {
        if matches!(self.stage, Stage::Failed) {
            Some(Issue::DecodeFailed)
        } else {
            self.issue
        }
    }

    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
}

impl Drop for AudioPreview {
    fn drop(&mut self) {
        self.reset();
    }
}

fn decode(input: &Path, cancellation: Cancellation) -> io::Result<PreviewFile> {
    let output = preview_path();
    let mut task = Task {
        cancellation,
        progress: &mut |_| {},
    };
    match converting_audio::preview_wav(input, &output, &mut task) {
        Ok(()) => Ok(PreviewFile(output)),
        Err(err) => {
            let _ = fs::remove_file(&output);
            Err(err)
        }
    }
}

fn preview_path() -> PathBuf {
    let id = FILES.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or_default();
    std::env::temp_dir().join(format!(
        "converting-preview-{}-{id}-{nanos}.wav",
        std::process::id()
    ))
}

pub fn format_time(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_preview_times() {
        assert_eq!(format_time(Duration::ZERO), "0:00");
        assert_eq!(format_time(Duration::from_secs(65)), "1:05");
        assert_eq!(format_time(Duration::from_secs(3661)), "1:01:01");
    }

    #[test]
    fn temporary_files_are_removed_on_drop() {
        let path = preview_path();
        fs::write(&path, b"wav").unwrap();
        drop(PreviewFile(path.clone()));
        assert!(!path.exists());
    }
}
