use crate::image_preview::{ImagePreview, Request as ImageRequest, format_size, parse_resize};
use crate::preview::{AudioPreview, Issue, format_time};
use converting_core::{Cancellation, Task};
use converting_image::{Resize, Tuning};
use eframe::egui::{self, Color32, RichText};
use std::{
    collections::HashMap,
    fs, io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

const ACCENT: Color32 = Color32::from_rgb(13, 104, 94);
const ACCENT_HOVER: Color32 = Color32::from_rgb(9, 80, 74);
const ACCENT_DISABLED: Color32 = Color32::from_rgb(198, 215, 211);
const ACCENT_SOFT: Color32 = Color32::from_rgb(222, 242, 236);
const CARD_BORDER: Color32 = Color32::from_rgb(216, 226, 225);
const PANEL_BG: Color32 = Color32::from_rgb(242, 247, 246);
const INK: Color32 = Color32::from_rgb(23, 44, 45);
const MUTED: Color32 = Color32::from_rgb(80, 105, 106);
const CONTENT_WIDTH: f32 = 640.;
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
            .with_inner_size([600., 690.])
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
                style.spacing.item_spacing = egui::vec2(8., 8.);
                style.spacing.button_padding = egui::vec2(12., 8.);
                style.visuals.selection.bg_fill = ACCENT_SOFT;
                style.visuals.selection.stroke = egui::Stroke::new(1.5, ACCENT);
                style.visuals.override_text_color = Some(INK);
                style.visuals.widgets.inactive.weak_bg_fill = PANEL_BG;
                style.visuals.widgets.hovered.weak_bg_fill = ACCENT_SOFT;
                style.visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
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
        resize: Resize,
        level: Option<u8>,
        task: &mut Task<'_>,
    ) -> io::Result<()> {
        match (self, preset.audio, preset.video, preset.image) {
            (Self::Audio, _, _, _) if preset.ncm_native => {
                converting_audio::ncm_extract(input, output, task)
            }
            (Self::Audio, Some(profile), _, _) => {
                converting_audio::convert(input, output, profile, task)
            }
            (Self::Video, _, Some(profile), _) => {
                converting_video::convert(input, output, profile, task)
            }
            (Self::Image, _, _, Some(profile)) => {
                converting_image::convert_with_tuning(input, output, profile, resize, level, task)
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
    ncm_native: bool,
}

impl Preset {
    fn audio(profile: converting_audio::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: Some(profile),
            video: None,
            image: None,
            ncm_native: false,
        }
    }

    /// NCM 无损导出预设：转换时按探测到的源格式直接封装。
    fn ncm_native(profile: converting_audio::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: Some(profile),
            video: None,
            image: None,
            ncm_native: true,
        }
    }

    fn video(profile: converting_video::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: None,
            video: Some(profile),
            image: None,
            ncm_native: false,
        }
    }

    fn image(profile: converting_image::Profile) -> Self {
        Self {
            label: profile.label,
            extension: profile.extension,
            audio: None,
            video: None,
            image: Some(profile),
            ncm_native: false,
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
    /// 当前源是 .ncm 文件时，预设列表按源格式重建（无损导出优先）。
    ncm: bool,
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
    image_preview: ImagePreview,
    image_dimensions: [String; 2],
    image_scale: u32,
    image_custom_pixels: bool,
    image_tuning: HashMap<&'static str, u8>,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            chinese: false,
            active: Kind::Audio,
            media: Default::default(),
            job: None,
            preview: AudioPreview::default(),
            image_preview: ImagePreview::default(),
            image_dimensions: Default::default(),
            image_scale: 100,
            image_custom_pixels: false,
            image_tuning: HashMap::new(),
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
        egui::TopBottomPanel::top("tools")
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .stroke(egui::Stroke::new(1., CARD_BORDER))
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                content_column(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(28., 28.), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 8, ACCENT);
                        paint_swap_icon(ui.painter(), rect.shrink(6.), Color32::WHITE);
                        ui.label(RichText::new("Converting").strong().size(18.));
                    });
                    egui::Frame::new()
                        .fill(PANEL_BG)
                        .corner_radius(12)
                        .inner_margin(4)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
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
            RichText::new(label).color(MUTED)
        };
        if ui
            .add_sized(
                [ui.available_width(), 34.],
                egui::Button::new(text)
                    .selected(selected)
                    .corner_radius(8)
                    .truncate(),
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
        let suffix = match active {
            Kind::Audio => label(chinese, AUDIO_SUFFIX_ZH, AUDIO_SUFFIX_EN),
            Kind::Video => label(chinese, VIDEO_SUFFIX_ZH, VIDEO_SUFFIX_EN),
            Kind::Image => label(chinese, IMAGE_SUFFIX_ZH, IMAGE_SUFFIX_EN),
        };
        let dropping = idle && ui.input(|i| !i.raw.hovered_files.is_empty());
        let choose = card(ui, |ui| {
            section_heading(ui, "01", label(chinese, "输入文件", "Input file"));
            let action = if source.is_some() {
                label(chinese, "更换文件…", "Change file…")
            } else {
                label(chinese, "选择文件…", "Choose file…")
            };
            let clicked = egui::Frame::new()
                .fill(if dropping { ACCENT_SOFT } else { PANEL_BG })
                .stroke(egui::Stroke::new(
                    1.,
                    if dropping { ACCENT } else { CARD_BORDER },
                ))
                .corner_radius(10)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 5.;
                        if let Some(path) = &source {
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            ui.add(
                                egui::Label::new(RichText::new(name).strong().size(15.)).truncate(),
                            )
                            .on_hover_text(path.display().to_string());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(path.display().to_string())
                                        .color(MUTED)
                                        .size(12.),
                                )
                                .truncate(),
                            );
                        } else {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(28., 28.), egui::Sense::hover());
                            paint_upload_icon(ui.painter(), rect);
                            ui.label(RichText::new(placeholder).strong().size(15.));
                        }
                        ui.add_enabled(idle, secondary_button(action)).clicked()
                    })
                    .inner
                })
                .inner;
            ui.label(RichText::new(suffix).color(MUTED).size(12.));
            clicked
        });
        let picked = if choose {
            rfd::FileDialog::new().pick_file()
        } else {
            None
        };
        if let Some(path) = picked {
            self.set_source(path);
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
                        ui.label(
                            RichText::new(label(chinese, "正在准备预览…", "Preparing preview…"))
                                .color(MUTED),
                        );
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
                        ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                format_time(position),
                                format_time(duration)
                            ))
                            .monospace()
                            .color(MUTED),
                        );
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
            section_heading(ui, "02", label(chinese, "输出格式", "Output format"));
            if let Some(preset) = media.preset() {
                let labels: Vec<&'static str> = media
                    .profiles
                    .iter()
                    .flatten()
                    .map(|profile| profile.label)
                    .collect();
                ui.add_enabled_ui(idle, |ui| {
                    egui::ComboBox::from_id_salt("format")
                        .width(ui.available_width())
                        .selected_text(preset.label)
                        .truncate()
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
            } else if media.profiles.is_none() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(label(
                            chinese,
                            "正在检测可用格式…",
                            "Checking available formats…",
                        ))
                        .color(MUTED),
                    );
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(label(
                            chinese,
                            "请安装 FFmpeg 并加入 PATH",
                            "Install FFmpeg and add it to PATH",
                        ))
                        .color(MUTED),
                    );
                    if ui
                        .add_enabled(idle, secondary_button(label(chinese, "重新检测", "Retry")))
                        .clicked()
                    {
                        media.profiles = None;
                        ui.ctx().request_repaint();
                    }
                });
            }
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
                ui.add(egui::Label::new(RichText::new(&preview).color(MUTED).size(12.)).truncate())
                    .on_hover_text(preview);
            } else {
                ui.label(
                    RichText::new(label(
                        chinese,
                        "另存为新文件，不覆盖原件",
                        "Saves a new file, keeps the original",
                    ))
                    .color(MUTED)
                    .size(12.),
                );
            }
        });
    }

    fn set_source(&mut self, path: PathBuf) {
        match self.active {
            Kind::Audio => self.preview.reset(),
            Kind::Image => self.image_preview.restart(),
            Kind::Video => {}
        }

        let is_ncm = self.active == Kind::Audio
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ncm"));
        let media = self.current_mut();
        if is_ncm != media.ncm {
            media.ncm = is_ncm;
            media.probe = None;
            media.profiles = None;
            media.selected = 0;
            if is_ncm {
                let source = path.clone();
                media.probe = Some(thread::spawn(move || {
                    converting_audio::ncm_presets(&source).map(|profiles| {
                        let mut presets: Vec<Preset> = profiles
                            .into_iter()
                            .map(|profile| {
                                if profile.is_ncm_native() {
                                    Preset::ncm_native(profile)
                                } else {
                                    Preset::audio(profile)
                                }
                            })
                            .collect();
                        // 无损导出固定排在首位。
                        presets.sort_by_key(|p| !p.ncm_native);
                        presets
                    })
                }));
            }
        }

        self.current_mut().source = Some(path);
        self.current_mut().status.clear();
    }

    fn image_settings(&mut self, ui: &mut egui::Ui, idle: bool) {
        let chinese = self.chinese;
        card(ui, |ui| {
            ui.label(RichText::new(label(chinese, "像素尺寸", "Pixel dimensions")).strong());
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(
                        &mut self.image_custom_pixels,
                        false,
                        label(chinese, "等比缩放", "Scale proportionally"),
                    );
                    ui.selectable_value(
                        &mut self.image_custom_pixels,
                        true,
                        label(chinese, "自定义宽高", "Custom dimensions"),
                    );
                });
            });
            if !self.image_custom_pixels {
                ui.add_enabled_ui(idle, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().slider_width =
                            (ui.available_width() - 125.).clamp(80., 220.);
                        ui.add(egui::Slider::new(&mut self.image_scale, 1..=200).suffix("%"));
                        if self.image_scale != 100
                            && ui
                                .small_button(label(chinese, "恢复 100%", "Reset to 100%"))
                                .clicked()
                        {
                            self.image_scale = 100;
                        }
                    });
                });
                ui.label(RichText::new(label(chinese, "100% 保留原尺寸。缩放保持原比例，必要时将长边限制在 8192 px。", "100% keeps the original size. Scaling keeps the aspect ratio and limits the long edge to 8192 px if needed.")).size(12.).color(MUTED));
                return;
            }
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, value) in [
                        label(chinese, "宽", "Width"),
                        label(chinese, "高", "Height"),
                    ]
                    .into_iter()
                    .zip(&mut self.image_dimensions)
                    {
                        ui.label(name);
                        ui.add(
                            egui::TextEdit::singleline(value)
                                .hint_text(label(chinese, "自动", "Auto"))
                                .desired_width(60.)
                                .char_limit(8),
                        );
                    }
                    ui.label(RichText::new("px").color(MUTED));
                    if self.image_dimensions.iter().any(|value| !value.is_empty())
                        && ui
                            .small_button(label(chinese, "恢复原尺寸", "Reset size"))
                            .clicked()
                    {
                        self.image_dimensions = Default::default();
                    }
                });
            });
            let (hint, color) = if parse_resize(&self.image_dimensions).is_err() {
                (
                    label(
                        chinese,
                        "请输入 1–8192 的整数，或留空。",
                        "Enter a whole number from 1 to 8192, or leave it blank.",
                    ),
                    ERROR,
                )
            } else {
                (
                    label(
                        chinese,
                        "只填一边会保持比例；两边都填时按指定尺寸输出，比例不同会拉伸或压扁，不会裁切。",
                        "Set one side to keep the aspect ratio. Set both for exact dimensions; a different ratio stretches the image without cropping.",
                    ),
                    MUTED,
                )
            };
            ui.label(RichText::new(hint).size(12.).color(color));
        });
    }

    fn image_tuning_card(&mut self, ui: &mut egui::Ui, idle: bool) {
        let Some(profile) = self.current().preset().and_then(|preset| preset.image) else {
            return;
        };
        let Some(tuning) = profile.tuning() else {
            return;
        };
        let default = tuning.default_level();
        let level = self
            .image_tuning
            .entry(profile.extension)
            .or_insert(default);
        let chinese = self.chinese;
        let (title, hint) = match tuning {
            Tuning::LossyQuality { .. } => (
                label(chinese, "图片质量", "Image quality"),
                label(
                    chinese,
                    "质量越高，文件通常越大。",
                    "Higher quality usually makes the file larger.",
                ),
            ),
            Tuning::PngCompression => (
                label(chinese, "PNG 压缩等级", "PNG compression level"),
                label(
                    chinese,
                    "压缩等级越高，编码通常越慢，文件可能更小；像素不变。",
                    "Higher compression can reduce file size but takes longer. Pixels stay unchanged.",
                ),
            ),
        };
        card(ui, |ui| {
            ui.label(RichText::new(title).strong());
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() - 125.).clamp(80., 220.);
                    ui.add(egui::Slider::new(level, tuning.range()));
                    if *level != default
                        && ui
                            .small_button(label(chinese, "恢复默认", "Reset to default"))
                            .clicked()
                    {
                        *level = default;
                    }
                });
            });
            ui.label(RichText::new(hint).size(12.).color(MUTED));
        });
    }

    fn selected_image_level(&self, profile: converting_image::Profile) -> Option<u8> {
        let default = profile.tuning()?.default_level();
        self.image_tuning
            .get(profile.extension)
            .copied()
            .filter(|value| *value != default)
    }

    fn image_resize(&self) -> io::Result<Resize> {
        if self.image_custom_pixels {
            parse_resize(&self.image_dimensions)
        } else {
            Resize::percent(self.image_scale)
        }
    }

    fn image_request(&self) -> Option<ImageRequest> {
        if self.active != Kind::Image {
            return None;
        }
        let profile = self.current().preset()?.image?;
        Some(ImageRequest {
            source: self.current().source.clone()?,
            profile,
            resize: self.image_resize().ok()?,
            level: self.selected_image_level(profile),
        })
    }

    fn image_preview_card(&mut self, ui: &mut egui::Ui, idle: bool) {
        let chinese = self.chinese;
        let recalculate = card(ui, |ui| {
            let clicked = ui
                .horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(label(chinese, "输出预览", "Output preview"))
                            .strong()
                            .size(16.),
                    );
                    ui.add_enabled(
                        idle,
                        secondary_button(label(chinese, "重新计算", "Recalculate")),
                    )
                    .clicked()
                })
                .inner;
            match &self.image_preview.result {
                Some(Ok(result)) => {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            label(chinese, "输出文件大小", "Output file size"),
                            format_size(result.bytes)
                        ))
                        .strong(),
                    );
                    if let Some(texture) = &result.thumbnail {
                        ui.vertical_centered(|ui| {
                            ui.add(
                                egui::Image::from_texture(texture)
                                    .max_size(egui::vec2(ui.available_width(), 165.)),
                            );
                        });
                    } else {
                        ui.label(
                            RichText::new(label(
                                chinese,
                                "已测得文件大小，但无法显示缩略图。",
                                "File size measured, but the thumbnail is unavailable.",
                            ))
                            .color(MUTED),
                        );
                    }
                }
                Some(Err(error)) => {
                    ui.label(
                        RichText::new(label(
                            chinese,
                            "无法生成输出预览，请检查图片和尺寸。",
                            "Could not render the preview. Check the input image and dimensions.",
                        ))
                        .color(ERROR),
                    )
                    .on_hover_text(error.to_string());
                }
                None => {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(label(
                                chinese,
                                "正在试编码并计算文件大小…",
                                "Encoding a preview to measure file size…",
                            ))
                            .color(MUTED),
                        );
                    });
                }
            }
            clicked
        });
        if recalculate {
            self.image_preview.restart();
            ui.ctx().request_repaint();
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
        let level = preset
            .image
            .and_then(|profile| self.selected_image_level(profile));
        let resize = if active == Kind::Image {
            let Ok(resize) = self.image_resize() else {
                return;
            };
            resize
        } else {
            Resize::default()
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
            active.convert(&input, &output, preset, resize, level, &mut task)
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

fn content_column(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    let available = ui.available_width();
    let width = available.min(CONTENT_WIDTH);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.add_space((available - width) / 2.);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 8.;
            add_contents(ui);
        });
    });
}

fn section_heading(ui: &mut egui::Ui, step: &str, text: &str) {
    ui.horizontal(|ui| {
        egui::Frame::new()
            .fill(ACCENT_SOFT)
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.label(RichText::new(step).monospace().size(11.).color(ACCENT))
            });
        ui.label(RichText::new(text).strong().size(16.));
    });
}

fn paint_upload_icon(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, 8, ACCENT_SOFT);
    let c = rect.center();
    let stroke = egui::Stroke::new(1.6, ACCENT);
    for (from, to) in [
        ((0., 4.), (0., -6.)),
        ((-4., -2.), (0., -6.)),
        ((0., -6.), (4., -2.)),
        ((-7., 3.), (-7., 7.)),
        ((-7., 7.), (7., 7.)),
        ((7., 7.), (7., 3.)),
    ] {
        painter.line_segment(
            [c + egui::vec2(from.0, from.1), c + egui::vec2(to.0, to.1)],
            stroke,
        );
    }
}

fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1., CARD_BORDER))
        .corner_radius(14)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

fn secondary_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).strong().color(ACCENT))
        .fill(ACCENT_SOFT)
        .corner_radius(8)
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
    let color = if enabled { Color32::WHITE } else { MUTED };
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
    let fill = if !enabled {
        ACCENT_DISABLED
    } else if response.hovered() || response.is_pointer_button_down_on() {
        ACCENT_HOVER
    } else {
        ACCENT
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 11, fill);
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(2.),
            9,
            egui::Stroke::new(1.5, color),
            egui::StrokeKind::Inside,
        );
    }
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
            self.set_source(path);
        }
        self.sync_preview();
        let active = self.active;
        let chinese = self.chinese;
        let (title, subtitle) = match active {
            Kind::Audio => (
                label(chinese, "音频转换", "Audio conversion"),
                label(
                    chinese,
                    "使用第一条音轨，也可以从视频提取音频",
                    "Use the first audio track, including from video files",
                ),
            ),
            Kind::Video => (
                label(chinese, "视频转换", "Video conversion"),
                label(
                    chinese,
                    "使用第一条视频轨与第一条音轨",
                    "Use the first video track and first audio track",
                ),
            ),
            Kind::Image => (
                label(chinese, "图片转换", "Image conversion"),
                label(
                    chinese,
                    "转换静态图片，动图仅保留首帧",
                    "Convert still images or the first frame of an animation",
                ),
            ),
        };
        let running = self.job.is_some();
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .stroke(egui::Stroke::new(1., CARD_BORDER))
                    .inner_margin(egui::Margin::symmetric(20, 9)),
            )
            .show(ctx, |ui| {
                content_column(ui, |ui| {
                    let status = &self.current().status;
                    let text = if status.is_empty() {
                        label(chinese, "就绪", "Ready")
                    } else {
                        status
                    };
                    ui.horizontal(|ui| {
                        if running {
                            ui.add(egui::Spinner::new().size(12.).color(ACCENT));
                        } else {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(12., 12.), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 3., MUTED);
                        }
                        ui.add(egui::Label::new(RichText::new(text).color(MUTED)).truncate())
                            .on_hover_text(text);
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(PANEL_BG).inner_margin(21))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        content_column(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 8.;
                            ui.heading(RichText::new(title).strong().size(27.));
                            ui.label(RichText::new(subtitle).color(MUTED));
                            ui.add_space(4.);
                            self.input_card(ui, idle);
                            self.sync_preview();
                            let has_source = self.current().source.is_some();
                            if active == Kind::Audio && has_source {
                                self.preview_card(ui);
                            } else if active == Kind::Image && has_source {
                                self.image_settings(ui, idle);
                            }
                            let ready = has_source
                                && self.current().preset().is_some()
                                && (active != Kind::Image || self.image_resize().is_ok());
                            let clicked = ui
                                .vertical_centered(|ui| {
                                    convert_button(ui, running || ready, running, chinese)
                                })
                                .inner;
                            if clicked {
                                if let Some(job) = &self.job {
                                    job.cancel.cancel();
                                } else {
                                    self.run_file();
                                }
                                ctx.request_repaint();
                            }
                            self.output_card(ui, idle);
                            if active == Kind::Image && has_source {
                                self.image_tuning_card(ui, idle);
                            }
                            let request = self.image_request();
                            let show_preview = request.is_some();
                            self.image_preview.update(ctx, request);
                            if show_preview {
                                self.image_preview_card(ui, idle && has_source);
                            }
                        });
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
