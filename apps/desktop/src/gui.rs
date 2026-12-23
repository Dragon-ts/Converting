use converting_core::{Cancellation, Task};
use eframe::egui::{self, Color32, RichText};
use std::{
    fs, io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

const ACCENT: Color32 = Color32::from_rgb(32, 92, 113);

pub fn open() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560., 470.])
            .with_min_inner_size([420., 400.]),
        ..Default::default()
    };
    eframe::run_native(
        "Converting",
        options,
        Box::new(|cc| {
            let ctx = &cc.egui_ctx;
            ctx.set_visuals(egui::Visuals::light());
            ctx.style_mut(|style| {
                style.spacing.item_spacing = egui::vec2(10., 10.);
                style.spacing.button_padding = egui::vec2(14., 8.);
                style.visuals.selection.bg_fill = Color32::from_rgb(202, 228, 236);
                for font in style.text_styles.values_mut() {
                    font.size += 2.;
                }
            });
            Ok(Box::new(Window {
                chinese: install_font(ctx),
                ..Default::default()
            }))
        }),
    )
}

fn install_font(ctx: &egui::Context) -> bool {
    let Some(bytes) = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/mnt/c/Windows/Fonts/msyh.ttc",
    ]
    .iter()
    .find_map(|path| fs::read(path).ok()) else {
        return false;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
    for family in fonts.families.values_mut() {
        family.push("cjk".into());
    }
    ctx.set_fonts(fonts);
    true
}

fn label(chinese: bool, zh: &'static str, en: &'static str) -> &'static str {
    if chinese { zh } else { en }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Audio,
    Video,
}

impl Kind {
    fn index(self) -> usize {
        match self {
            Self::Audio => 0,
            Self::Video => 1,
        }
    }

    fn probe(self) -> io::Result<Vec<Preset>> {
        match self {
            Self::Audio => converting_audio::available()
                .map(|profiles| profiles.into_iter().map(Preset::audio).collect()),
            Self::Video => converting_video::available()
                .map(|profiles| profiles.into_iter().map(Preset::video).collect()),
        }
    }

    fn convert(
        self,
        input: &std::path::Path,
        output: &std::path::Path,
        preset: Preset,
        task: &mut Task<'_>,
    ) -> io::Result<()> {
        match (self, preset.audio, preset.video) {
            (Self::Audio, Some(profile), _) => {
                converting_audio::convert(input, output, profile, task)
            }
            (Self::Video, _, Some(profile)) => {
                converting_video::convert(input, output, profile, task)
            }
            _ => Err(io::Error::other("Preset does not match conversion mode")),
        }
    }
}

#[derive(Clone, Copy)]
struct Preset {
    label: &'static str,
    extension: &'static str,
    audio: Option<converting_audio::Profile>,
    video: Option<converting_video::Profile>,
}

impl Preset {
    fn audio(profile: converting_audio::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: Some(profile),
            video: None,
        }
    }

    fn video(profile: converting_video::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: None,
            video: Some(profile),
        }
    }
}

struct Job {
    cancel: Cancellation,
    bytes: Arc<AtomicU64>,
    handle: thread::JoinHandle<io::Result<()>>,
}

#[derive(Default)]
struct Media {
    source: Option<PathBuf>,
    probe: Option<thread::JoinHandle<io::Result<Vec<Preset>>>>,
    profiles: Option<Vec<Preset>>,
    selected: usize,
    status: String,
}

impl Media {
    fn preset(&self) -> Option<Preset> {
        self.profiles.as_ref()?.get(self.selected).copied()
    }
}

struct Window {
    chinese: bool,
    active: Kind,
    media: [Media; 2],
    job: Option<Job>,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            chinese: false,
            active: Kind::Audio,
            media: Default::default(),
            job: None,
        }
    }
}

impl Window {
    fn label(&self, zh: &'static str, en: &'static str) -> &'static str {
        label(self.chinese, zh, en)
    }

    fn current(&self) -> &Media {
        &self.media[self.active.index()]
    }

    fn current_mut(&mut self) -> &mut Media {
        &mut self.media[self.active.index()]
    }

    fn navigation(&mut self, ctx: &egui::Context, idle: bool) {
        egui::TopBottomPanel::bottom("tools")
            .exact_height(52.)
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(8))
            .show(ctx, |ui| {
                ui.add_enabled_ui(idle, |ui| {
                    ui.columns(2, |cols| {
                        let audio = self.label("音频", "Audio");
                        self.tab(&mut cols[0], Kind::Audio, audio);
                        let video = self.label("视频", "Video");
                        self.tab(&mut cols[1], Kind::Video, video);
                    });
                });
            });
        let active = self.active;
        let media = &mut self.media[active.index()];
        if media.profiles.is_none() {
            let probe = media
                .probe
                .get_or_insert_with(|| thread::spawn(move || active.probe()));
            if probe.is_finished() {
                media.profiles = Some(
                    media
                        .probe
                        .take()
                        .unwrap()
                        .join()
                        .ok()
                        .and_then(Result::ok)
                        .unwrap_or_default(),
                );
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    fn tab(&mut self, ui: &mut egui::Ui, kind: Kind, label: &str) {
        let selected = self.active == kind;
        let text = if selected {
            RichText::new(label).strong().color(ACCENT)
        } else {
            RichText::new(label)
        };
        let fill = if selected {
            Color32::from_rgb(231, 243, 247)
        } else {
            Color32::WHITE
        };
        if ui
            .add_sized(
                [ui.available_width(), 36.],
                egui::Button::new(text)
                    .fill(fill)
                    .stroke(egui::Stroke::NONE),
            )
            .clicked()
            && !selected
        {
            self.active = kind;
            self.current_mut().status.clear();
        }
    }

    fn format_options(&mut self, ui: &mut egui::Ui) {
        let chinese = self.chinese;
        let media = self.current_mut();
        if let Some(preset) = media.preset() {
            ui.label(label(chinese, "输出格式", "Format"));
            ui.allocate_ui_with_layout(
                egui::vec2(175., 34.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let labels: Vec<&'static str> = media
                        .profiles
                        .iter()
                        .flatten()
                        .map(|profile| profile.label)
                        .collect();
                    egui::ComboBox::from_id_salt("format")
                        .width(175.)
                        .selected_text(preset.label)
                        .show_ui(ui, |ui| {
                            for (index, item) in labels.into_iter().enumerate() {
                                if ui
                                    .selectable_value(&mut media.selected, index, item)
                                    .changed()
                                {
                                    media.status.clear();
                                }
                            }
                        });
                },
            );
        } else if media.profiles.is_none() {
            ui.spinner();
        } else {
            ui.label(label(
                chinese,
                "请安装 FFmpeg 并加入 PATH",
                "Install FFmpeg on PATH",
            ));
            if ui.button(label(chinese, "重新检测", "Retry")).clicked() {
                media.profiles = None;
                ui.ctx().request_repaint();
            }
        }
    }

    fn run_file(&mut self) {
        let active = self.active;
        let Some(input) = self.current().source.clone() else {
            return;
        };
        let Some(preset) = self.current().preset() else {
            return;
        };
        let mut picker = rfd::FileDialog::new();
        if let Some(parent) = input.parent() {
            picker = picker.set_directory(parent);
        }
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        let Some(mut output) = picker
            .set_file_name(output_name(&stem, preset.extension))
            .save_file()
        else {
            return;
        };
        ensure_extension(&mut output, preset.extension);
        let cancel = Cancellation::default();
        let cancellation = cancel.clone();
        let bytes = Arc::new(AtomicU64::default());
        let count = bytes.clone();
        let handle = thread::spawn(move || {
            let mut task = Task {
                cancellation,
                progress: &mut |n| count.store(n, Ordering::Relaxed),
            };
            active.convert(&input, &output, preset, &mut task)
        });
        self.job = Some(Job {
            cancel,
            bytes,
            handle,
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let active = self.active;
        let chinese = self.chinese;
        if !job.handle.is_finished() {
            let bytes = job.bytes.load(Ordering::Relaxed);
            self.media[active.index()].status = format!(
                "{}  {:.1} MB",
                label(chinese, "转换中", "Converting"),
                bytes as f64 / 1e6
            );
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        let result = self
            .job
            .take()
            .unwrap()
            .handle
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("Worker stopped")));
        self.media[active.index()].status = match result {
            Ok(()) => label(chinese, "已保存新文件", "File saved").into(),
            Err(e) => match e.kind() {
                io::ErrorKind::AlreadyExists => {
                    label(chinese, "文件已存在，请换个名称", "Choose a new filename").into()
                }
                io::ErrorKind::Interrupted => label(chinese, "已取消", "Cancelled").into(),
                io::ErrorKind::InvalidData => match active {
                    Kind::Audio => label(
                        chinese,
                        "无法转换，请检查音轨或格式",
                        "Check the audio track or format",
                    )
                    .into(),
                    Kind::Video => label(
                        chinese,
                        "无法转换，请检查视频轨、音轨或格式",
                        "Check the video or audio track and format",
                    )
                    .into(),
                },
                _ => e.to_string(),
            },
        };
    }
}

fn output_name(stem: &str, extension: &str) -> String {
    format!("{stem}.converted.{extension}")
}

fn ensure_extension(path: &mut PathBuf, extension: &str) {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        path.as_mut_os_string().push(format!(".{extension}"));
    }
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        let idle = self.job.is_none();
        self.navigation(ctx, idle);
        if idle
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.current_mut().source = Some(path);
            self.current_mut().status.clear();
        }
        let active = self.active;
        let chinese = self.chinese;
        let (title, subtitle, placeholder) = match active {
            Kind::Audio => (
                label(chinese, "音频转换", "Audio conversion"),
                label(
                    chinese,
                    "自动识别格式  ·  另存为新文件",
                    "Auto-detect input  ·  Save to a new file",
                ),
                label(chinese, "拖入音频或视频文件", "Drop audio or video here"),
            ),
            Kind::Video => (
                label(chinese, "视频格式转换", "Video conversion"),
                label(
                    chinese,
                    "转换第一条视频轨和音轨  ·  另存为新文件",
                    "Convert first video and audio track  ·  Save to a new file",
                ),
                label(chinese, "拖入视频文件", "Drop a video here"),
            ),
        };
        let file_name = self
            .current()
            .source
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(247, 249, 250))
                    .inner_margin(22),
            )
            .show(ctx, |ui| {
                ui.heading(RichText::new(title).strong());
                ui.weak(subtitle);
                let size = egui::vec2(ui.available_width(), ui.available_height() - 54.);
                ui.allocate_ui(size, |ui| {
                    ui.set_min_size(size);
                    ui.vertical_centered(|ui| {
                        ui.add_space((size.y * 0.5 - 60.).max(0.));
                        ui.add(
                            egui::Label::new(
                                file_name
                                    .as_deref()
                                    .map(ToOwned::to_owned)
                                    .unwrap_or_else(|| placeholder.into()),
                            )
                            .truncate(),
                        );
                        if ui
                            .add_enabled(
                                idle,
                                egui::Button::new(label(chinese, "选择文件…", "Choose file…")),
                            )
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new().pick_file()
                        {
                            self.current_mut().source = Some(path);
                            self.current_mut().status.clear();
                        }
                        ui.add_enabled_ui(idle, |ui| self.format_options(ui));
                        ui.weak(label(
                            chinese,
                            "另存为新文件，不覆盖原件",
                            "Saves a new file without overwriting",
                        ));
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let action = if idle {
                        label(chinese, "转换并另存…", "Save as…")
                    } else {
                        label(chinese, "取消", "Cancel")
                    };
                    let enabled = if idle {
                        self.current().source.is_some() && self.current().preset().is_some()
                    } else {
                        true
                    };
                    if ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(RichText::new(action).color(Color32::WHITE))
                                .fill(ACCENT),
                        )
                        .clicked()
                    {
                        if let Some(job) = &self.job {
                            job.cancel.cancel();
                        } else {
                            self.run_file();
                            ctx.request_repaint();
                        }
                    }
                    let status = &self.current().status;
                    ui.add(egui::Label::new(status).truncate())
                        .on_hover_text(status);
                });
            });
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(job) = self.job.take() {
            job.cancel.cancel();
            let _ = job.handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_names_and_extensions_are_enforced() {
        assert_eq!(output_name("clip", "mp4"), "clip.converted.mp4");
        let mut path = PathBuf::from("out.webm");
        ensure_extension(&mut path, "mp4");
        assert_eq!(path, PathBuf::from("out.webm.mp4"));
        let mut path = PathBuf::from("out.MP4");
        ensure_extension(&mut path, "mp4");
        assert_eq!(path, PathBuf::from("out.MP4"));
    }
}
