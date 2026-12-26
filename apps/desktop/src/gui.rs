use crate::preview::{AudioPreview, Issue, format_time};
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
const ACCENT_HOVER: Color32 = Color32::from_rgb(23, 76, 94);
const ACCENT_DISABLED: Color32 = Color32::from_rgb(185, 198, 205);
const CARD_BORDER: Color32 = Color32::from_rgb(219, 229, 233);
const PANEL_BG: Color32 = Color32::from_rgb(247, 249, 250);
const ERROR: Color32 = Color32::from_rgb(163, 58, 50);
const AUDIO_SUFFIX_ZH: &str = "输入后缀：mp3 / flac / wav / m4a / opus / ogg / aac / aiff / wma / wv / ac3 / eac3 / caf / au / amr；也可读取常见视频文件中的音轨";
const AUDIO_SUFFIX_EN: &str = "Input suffixes: mp3 / flac / wav / m4a / opus / ogg / aac / aiff / wma / wv / ac3 / eac3 / caf / au / amr; also reads audio from common video files";
const VIDEO_SUFFIX_ZH: &str = "输入后缀：mp4 / mkv / webm / mov / avi / flv / mpg / ts / wmv / 3gp / vob / ogv 等常见视频文件";
const VIDEO_SUFFIX_EN: &str = "Input suffixes: mp4 / mkv / webm / mov / avi / flv / mpg / ts / wmv / 3gp / vob / ogv and other common video files";
const IMAGE_SUFFIX_ZH: &str = "输入后缀：png / jpg / jpeg / webp / bmp / gif / tif / tiff / ico";
const IMAGE_SUFFIX_EN: &str =
    "Input suffixes: png / jpg / jpeg / webp / bmp / gif / tif / tiff / ico";

pub fn open() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
        .expect("embedded icon must be a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([580., 660.])
            .with_min_inner_size([460., 620.]),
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
    Image,
}

impl Kind {
    fn index(self) -> usize {
        match self {
            Self::Audio => 0,
            Self::Video => 1,
            Self::Image => 2,
        }
    }

    fn probe(self) -> io::Result<Vec<Preset>> {
        match self {
            Self::Audio => converting_audio::available()
                .map(|profiles| profiles.into_iter().map(Preset::audio).collect()),
            Self::Video => converting_video::available()
                .map(|profiles| profiles.into_iter().map(Preset::video).collect()),
            Self::Image => converting_image::available()
                .map(|profiles| profiles.into_iter().map(Preset::image).collect()),
        }
    }

    fn convert(
        self,
        input: &std::path::Path,
        output: &std::path::Path,
        preset: Preset,
        task: &mut Task<'_>,
    ) -> io::Result<()> {
        match (self, preset.audio, preset.video, preset.image) {
            (Self::Audio, Some(profile), _, _) => {
                converting_audio::convert(input, output, profile, task)
            }
            (Self::Video, _, Some(profile), _) => {
                converting_video::convert(input, output, profile, task)
            }
            (Self::Image, _, _, Some(profile)) => {
                converting_image::convert(input, output, profile, task)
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
    image: Option<converting_image::Profile>,
}

impl Preset {
    fn audio(profile: converting_audio::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: Some(profile),
            video: None,
            image: None,
        }
    }

    fn video(profile: converting_video::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: None,
            video: Some(profile),
            image: None,
        }
    }

    fn image(profile: converting_image::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: None,
            video: None,
            image: Some(profile),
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
    media: [Media; 3],
    job: Option<Job>,
    preview: AudioPreview,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            chinese: false,
            active: Kind::Audio,
            media: Default::default(),
            job: None,
            preview: AudioPreview::default(),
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
                    ui.columns(3, |cols| {
                        let audio = self.label("音频", "Audio");
                        self.tab(&mut cols[0], Kind::Audio, audio);
                        let video = self.label("视频", "Video");
                        self.tab(&mut cols[1], Kind::Video, video);
                        let image = self.label("图片", "Image");
                        self.tab(&mut cols[2], Kind::Image, image);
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
            if kind != Kind::Audio {
                self.preview.pause();
            }
        }
    }

    fn input_card(&mut self, ui: &mut egui::Ui, idle: bool) {
        let chinese = self.chinese;
        let active = self.active;
        let source = self.current().source.clone();
        let placeholder = match active {
            Kind::Audio => label(
                chinese,
                "拖入音频或视频文件",
                "Drop an audio or video file here",
            ),
            Kind::Video => label(chinese, "拖入视频文件", "Drop a video file here"),
            Kind::Image => label(chinese, "拖入图片文件", "Drop an image file here"),
        };
        let picked = card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label(chinese, "输入", "Input"))
                        .strong()
                        .color(ACCENT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let action = if source.is_some() {
                        label(chinese, "更换文件…", "Change file…")
                    } else {
                        label(chinese, "选择文件…", "Choose file…")
                    };
                    if ui.add_enabled(idle, secondary_button(action)).clicked() {
                        rfd::FileDialog::new().pick_file()
                    } else {
                        None
                    }
                })
                .inner
            })
            .inner
            .or_else(|| {
                ui.add_space(2.);
                if let Some(path) = &source {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    let full_path = path.display().to_string();
                    ui.add(egui::Label::new(RichText::new(name).strong().size(16.)).truncate())
                        .on_hover_text(full_path.clone());
                    ui.add(egui::Label::new(RichText::new(full_path).weak()).truncate());
                } else {
                    ui.label(RichText::new(placeholder).size(15.));
                    ui.weak(label(
                        chinese,
                        "也可以直接把文件拖到窗口",
                        "Or drop a file anywhere in the window",
                    ));
                }
                None
            })
        });
        if let Some(path) = picked {
            if active == Kind::Audio {
                self.preview.reset();
            }
            self.current_mut().source = Some(path);
            self.current_mut().status.clear();
        }
    }

    fn sync_preview(&mut self) {
        let source = self.media[Kind::Audio.index()].source.clone();
        self.preview.sync_source(source.as_deref());
    }

    fn preview_card(&mut self, ui: &mut egui::Ui) {
        let chinese = self.chinese;
        let loading = self.preview.is_loading();
        let ready = self.preview.is_ready();
        let playing = self.preview.is_playing();
        let position = self.preview.position();
        let duration = self.preview.duration();
        let issue = self.preview.issue();
        let detail = self.preview.detail().map(str::to_owned);
        let mut toggle = false;
        let mut seek = None;
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label(chinese, "音频预览", "Audio preview"))
                        .strong()
                        .color(ACCENT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if loading {
                        ui.weak(label(chinese, "正在准备预览…", "Preparing preview…"));
                        ui.spinner();
                    } else if let Some(issue) = issue {
                        let text = match issue {
                            Issue::DecodeFailed => {
                                label(chinese, "无法预览此文件", "Cannot preview this file")
                            }
                            Issue::AudioUnavailable => label(
                                chinese,
                                "无法播放：没有可用的音频输出",
                                "Playback unavailable: no audio output",
                            ),
                            Issue::PlaybackFailed => label(chinese, "播放失败", "Playback failed"),
                        };
                        let response =
                            ui.add(egui::Label::new(RichText::new(text).color(ERROR)).truncate());
                        if let Some(detail) = &detail {
                            let _ = response.on_hover_text(detail);
                        }
                    } else {
                        ui.weak(format!(
                            "{} / {}",
                            format_time(position),
                            format_time(duration)
                        ));
                    }
                });
            });
            ui.spacing_mut().item_spacing.x = 8.;
            ui.horizontal(|ui| {
                toggle = play_button(ui, ready, playing);
                seek = seek_bar(ui, position, duration, ready && duration > Duration::ZERO);
            });
        });
        if toggle {
            self.preview.toggle();
            ui.ctx().request_repaint();
        }
        if let Some(target) = seek {
            self.preview.seek(target);
            ui.ctx().request_repaint();
        }
    }

    fn output_card(&mut self, ui: &mut egui::Ui, idle: bool) {
        let chinese = self.chinese;
        let media = self.current_mut();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label(chinese, "输出", "Output"))
                        .strong()
                        .color(ACCENT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(label(
                        chinese,
                        "另存为新文件，不覆盖原件",
                        "Saves a new file, keeps the original",
                    ));
                });
            });
            ui.add_space(2.);
            if let Some(preset) = media.preset() {
                let labels: Vec<&'static str> = media
                    .profiles
                    .iter()
                    .flatten()
                    .map(|profile| profile.label)
                    .collect();
                ui.horizontal(|ui| {
                    ui.label(label(chinese, "输出格式", "Format"));
                    ui.add_space(4.);
                    ui.add_enabled_ui(idle, |ui| {
                        egui::ComboBox::from_id_salt("format")
                            .width(190.)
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
                    });
                });
            } else if media.profiles.is_none() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(label(
                        chinese,
                        "正在检测可用格式…",
                        "Checking available formats…",
                    ));
                });
            } else {
                ui.horizontal(|ui| {
                    ui.weak(label(
                        chinese,
                        "请安装 FFmpeg 并加入 PATH",
                        "Install FFmpeg and add it to PATH",
                    ));
                    if ui
                        .add_enabled(idle, secondary_button(label(chinese, "重新检测", "Retry")))
                        .clicked()
                    {
                        media.profiles = None;
                        ui.ctx().request_repaint();
                    }
                });
            }
            ui.add_space(2.);
            let preview = media
                .preset()
                .zip(media.source.as_ref())
                .map(|(preset, path)| {
                    let stem = path
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "output".into());
                    format!(
                        "{}  {}",
                        label(chinese, "默认文件名", "Default name"),
                        output_name(&stem, preset.extension)
                    )
                });
            if let Some(preview) = preview {
                ui.add(egui::Label::new(RichText::new(preview).weak()).truncate());
            } else {
                ui.weak(label(
                    chinese,
                    "确认输入文件与输出格式后即可转换",
                    "Choose an input file and format to convert",
                ));
            }
        });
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
                    Kind::Image => label(
                        chinese,
                        "无法转换，请检查图片格式",
                        "Check the image format",
                    )
                    .into(),
                },
                _ => e.to_string(),
            },
        };
    }
}

fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1.0, CARD_BORDER))
        .corner_radius(12)
        .inner_margin(14)
        .show(ui, add_contents)
        .inner
}

fn secondary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text)
        .fill(Color32::from_rgb(235, 242, 245))
        .stroke(egui::Stroke::NONE)
}

fn play_button(ui: &mut egui::Ui, enabled: bool, playing: bool) -> bool {
    let size = 36.;
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let fill = if !enabled {
        Color32::from_rgb(224, 232, 235)
    } else if response.hovered() {
        ACCENT_HOVER
    } else {
        ACCENT
    };
    let icon = if enabled {
        Color32::WHITE
    } else {
        Color32::from_rgb(159, 173, 179)
    };
    let painter = ui.painter_at(rect);
    painter.circle_filled(rect.center(), size / 2., fill);
    let center = rect.center();
    if playing {
        let width = 4.5;
        let height = 14.;
        let gap = 4.;
        let left = egui::Rect::from_min_size(
            egui::pos2(center.x - gap / 2. - width, center.y - height / 2.),
            egui::vec2(width, height),
        );
        let right = egui::Rect::from_min_size(
            egui::pos2(center.x + gap / 2., center.y - height / 2.),
            egui::vec2(width, height),
        );
        painter.rect_filled(left, 1.5, icon);
        painter.rect_filled(right, 1.5, icon);
    } else {
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(center.x - 4., center.y - 6.5),
                egui::pos2(center.x + 7., center.y),
                egui::pos2(center.x - 4., center.y + 6.5),
            ],
            icon,
            egui::Stroke::NONE,
        ));
    }
    enabled && response.clicked()
}

fn seek_bar(
    ui: &mut egui::Ui,
    position: Duration,
    duration: Duration,
    enabled: bool,
) -> Option<Duration> {
    let height = 36.;
    let width = ui.available_width().max(1.);
    let sense = if enabled {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let track = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 10., rect.center().y - 3.),
        egui::vec2((rect.width() - 20.).max(1.), 6.),
    );
    let fraction = if duration.is_zero() {
        0.
    } else {
        (position.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.)
    };
    let knob_x = egui::lerp(track.left()..=track.right(), fraction as f32);
    let painter = ui.painter_at(rect);
    painter.rect_filled(track, 3., Color32::from_rgb(219, 229, 233));
    if fraction > 0. {
        let fill = egui::Rect::from_min_max(
            egui::pos2(track.left(), track.top()),
            egui::pos2(knob_x.max(track.left() + 6.), track.bottom()),
        );
        painter.rect_filled(fill, 3., if enabled { ACCENT } else { ACCENT_DISABLED });
    }
    let knob = egui::pos2(knob_x, rect.center().y);
    if enabled {
        let active = response.hovered() || response.dragged();
        painter.circle_filled(knob, 8., Color32::WHITE);
        painter.circle_stroke(
            knob,
            7.5,
            egui::Stroke::new(2., if active { ACCENT_HOVER } else { ACCENT }),
        );
    } else {
        painter.circle_filled(knob, 5.5, ACCENT_DISABLED);
    }
    if enabled && (response.clicked() || response.dragged()) {
        if let Some(pointer) = response.interact_pointer_pos() {
            let ratio = ((pointer.x - track.left()) / track.width()).clamp(0., 1.);
            return Some(Duration::from_secs_f64(
                duration.as_secs_f64() * ratio as f64,
            ));
        }
    }
    None
}

fn convert_button(ui: &mut egui::Ui, enabled: bool, running: bool, chinese: bool) -> bool {
    let text = if running {
        label(chinese, "取消", "Cancel")
    } else {
        label(chinese, "转换并另存…", "Convert & save…")
    };
    let color = Color32::WHITE;
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(15.), color);
    let icon_size = 22.;
    let gap = 8.;
    let padding = 20.;
    let height = 42.;
    let width = padding * 2. + icon_size + gap + galley.size().x;
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let response = response.on_hover_text(text);
    let fill = if !enabled {
        ACCENT_DISABLED
    } else if response.hovered() {
        ACCENT_HOVER
    } else {
        ACCENT
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, height / 2., fill);
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + padding + icon_size / 2., rect.center().y),
        egui::vec2(icon_size, icon_size),
    );
    if running {
        paint_stop_icon(&painter, icon_rect, color);
    } else {
        paint_swap_icon(&painter, icon_rect, color);
    }
    painter.galley(
        egui::pos2(
            icon_rect.right() + gap,
            rect.center().y - galley.size().y / 2.,
        ),
        galley,
        color,
    );
    enabled && response.clicked()
}

fn paint_swap_icon(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let stroke = egui::Stroke::new(2., color);
    let left = rect.left() + rect.width() * 0.04;
    let right = rect.right() - rect.width() * 0.04;
    let top = rect.center().y - rect.height() * 0.21;
    let bottom = rect.center().y + rect.height() * 0.21;
    let head = rect.height() * 0.23;
    painter.line_segment([egui::pos2(left, top), egui::pos2(right, top)], stroke);
    painter.line_segment(
        [egui::pos2(right - head, top - head), egui::pos2(right, top)],
        stroke,
    );
    painter.line_segment(
        [egui::pos2(right - head, top + head), egui::pos2(right, top)],
        stroke,
    );
    painter.line_segment(
        [egui::pos2(right, bottom), egui::pos2(left, bottom)],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(left + head, bottom - head),
            egui::pos2(left, bottom),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(left + head, bottom + head),
            egui::pos2(left, bottom),
        ],
        stroke,
    );
}

fn paint_stop_icon(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let square = egui::Rect::from_center_size(rect.center(), rect.size() * 0.56);
    painter.rect_filled(square, 2., color);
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
        self.preview.tick();
        if !ctx.input(|i| i.focused) {
            self.preview.pause();
        }
        let idle = self.job.is_none();
        self.navigation(ctx, idle);
        if idle
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            if self.active == Kind::Audio {
                self.preview.reset();
            }
            self.current_mut().source = Some(path);
            self.current_mut().status.clear();
        }
        self.sync_preview();
        let active = self.active;
        let chinese = self.chinese;
        let (title, subtitle) = match active {
            Kind::Audio => (
                label(chinese, "音频转换", "Audio conversion"),
                label(
                    chinese,
                    "转换第一条音轨 · 另存为新文件",
                    "Convert the first audio track · Save as a new file",
                ),
            ),
            Kind::Video => (
                label(chinese, "视频转换", "Video conversion"),
                label(
                    chinese,
                    "转换第一条视频轨与音轨 · 另存为新文件",
                    "Convert the first video and audio tracks · Save as a new file",
                ),
            ),
            Kind::Image => (
                label(chinese, "图片转换", "Image conversion"),
                label(
                    chinese,
                    "转换静态图片格式（动图取首帧） · 另存为新文件",
                    "Convert an image (first frame for animations) · Save as a new file",
                ),
            ),
        };
        let running = self.job.is_some();
        let ready = self.current().source.is_some() && self.current().preset().is_some();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(PANEL_BG).inner_margin(22))
            .show(ctx, |ui| {
                ui.heading(RichText::new(title).strong());
                ui.weak(subtitle);
                let suffix = match active {
                    Kind::Audio => label(chinese, AUDIO_SUFFIX_ZH, AUDIO_SUFFIX_EN),
                    Kind::Video => label(chinese, VIDEO_SUFFIX_ZH, VIDEO_SUFFIX_EN),
                    Kind::Image => label(chinese, IMAGE_SUFFIX_ZH, IMAGE_SUFFIX_EN),
                };
                ui.weak(suffix);
                ui.add_space(8.);
                self.input_card(ui, idle);
                self.sync_preview();
                if active == Kind::Audio && self.media[Kind::Audio.index()].source.is_some() {
                    ui.add_space(8.);
                    self.preview_card(ui);
                }
                ui.add_space(8.);
                let clicked = ui
                    .vertical_centered(|ui| convert_button(ui, running || ready, running, chinese))
                    .inner;
                if clicked {
                    if let Some(job) = &self.job {
                        job.cancel.cancel();
                    } else {
                        self.run_file();
                    }
                    ctx.request_repaint();
                }
                ui.add_space(8.);
                self.output_card(ui, idle);
                ui.add_space(8.);
                let status = self.current().status.clone();
                ui.vertical_centered(|ui| {
                    let text = if status.is_empty() {
                        label(chinese, "就绪", "Ready")
                    } else {
                        &status
                    };
                    ui.add(egui::Label::new(RichText::new(text).weak()).truncate());
                });
            });
        if self.preview.needs_repaint() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.preview.reset();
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
