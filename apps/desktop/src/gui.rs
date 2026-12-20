use converting_audio::Profile;
use converting_core::{Cancellation, Task};
use converting_platform::local_files;
use converting_text::NormalizeLf;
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

struct Job {
    cancel: Cancellation,
    bytes: Arc<AtomicU64>,
    handle: thread::JoinHandle<io::Result<()>>,
}

#[derive(Default)]
struct Window {
    chinese: bool,
    audio: bool,
    audio_source: Option<PathBuf>,
    probe: Option<thread::JoinHandle<io::Result<Vec<Profile>>>>,
    profiles: Option<Vec<Profile>>,
    selected: usize,
    file_mode: bool,
    text: String,
    source: Option<PathBuf>,
    status: String,
    job: Option<Job>,
}

fn normalize(text: &str) -> io::Result<String> {
    let mut out = Vec::new();
    Task {
        cancellation: Default::default(),
        progress: &mut |_| {},
    }
    .run(&NormalizeLf, &mut text.as_bytes(), &mut out)?;
    String::from_utf8(out).map_err(io::Error::other)
}

impl Window {
    fn label(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.chinese { zh } else { en }
    }

    fn source(&mut self) -> &mut Option<PathBuf> {
        if self.audio {
            &mut self.audio_source
        } else {
            &mut self.source
        }
    }

    fn navigation(&mut self, ctx: &egui::Context, idle: bool) {
        egui::TopBottomPanel::bottom("tools")
            .exact_height(52.)
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(8))
            .show(ctx, |ui| {
                ui.add_enabled_ui(idle, |ui| {
                    ui.columns(2, |cols| {
                        self.tab(&mut cols[0], false, self.label("文本", "Text"));
                        self.tab(&mut cols[1], true, self.label("音频", "Audio"));
                    });
                });
            });
        if self.audio && self.profiles.is_none() {
            let probe = self
                .probe
                .get_or_insert_with(|| thread::spawn(converting_audio::available));
            if probe.is_finished() {
                self.profiles = Some(
                    self.probe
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

    fn tab(&mut self, ui: &mut egui::Ui, audio: bool, label: &str) {
        let selected = self.audio == audio;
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
            self.audio = audio;
            self.status.clear();
        }
    }

    fn profile(&self) -> Option<Profile> {
        self.profiles.as_ref()?.get(self.selected).copied()
    }

    fn audio_options(&mut self, ui: &mut egui::Ui) {
        if let Some(profile) = self.profile() {
            ui.label(self.label("输出格式", "Format"));
            ui.allocate_ui_with_layout(
                egui::vec2(175., 34.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    egui::ComboBox::from_id_salt("audio-format")
                        .width(175.)
                        .selected_text(profile.label)
                        .show_ui(ui, |ui| {
                            for (index, item) in self.profiles.iter().flatten().enumerate() {
                                if ui
                                    .selectable_value(&mut self.selected, index, item.label)
                                    .changed()
                                {
                                    self.status.clear();
                                }
                            }
                        });
                },
            );
        } else if self.profiles.is_none() {
            ui.spinner();
        } else {
            ui.label(self.label("请安装 FFmpeg 并加入 PATH", "Install FFmpeg on PATH"));
            if ui.button(self.label("重新检测", "Retry")).clicked() {
                self.profiles = None;
                ui.ctx().request_repaint();
            }
        }
    }

    fn run_file(&mut self) {
        let Some(input) = self.source().clone() else {
            return;
        };
        let mut picker = rfd::FileDialog::new();
        if let Some(parent) = input.parent() {
            picker = picker.set_directory(parent);
        }
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        let audio = if self.audio { self.profile() } else { None };
        let name = match audio {
            Some(p) => format!("{stem}.converted.{}", p.extension),
            None => format!("{stem}.lf.txt"),
        };
        let Some(mut output) = picker.set_file_name(name).save_file() else {
            return;
        };
        if let Some(profile) = audio
            && !output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(profile.extension))
        {
            output
                .as_mut_os_string()
                .push(format!(".{}", profile.extension));
        }
        let cancel = Cancellation::default();
        let cancellation = cancel.clone();
        let bytes = Arc::new(AtomicU64::default());
        let count = bytes.clone();
        let handle = thread::spawn(move || {
            let mut task = Task {
                cancellation,
                progress: &mut |n| count.store(n, Ordering::Relaxed),
            };
            if let Some(profile) = audio {
                converting_audio::convert(&input, &output, profile, &mut task)
            } else {
                local_files(&input, &output, |reader, writer| {
                    task.run(&NormalizeLf, reader, writer)
                })
            }
        });
        self.job = Some(Job {
            cancel,
            bytes,
            handle,
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        if !job.handle.is_finished() {
            let bytes = job.bytes.load(Ordering::Relaxed);
            self.status = if self.audio {
                format!(
                    "{}  {:.1} MB",
                    self.label("转换中", "Converting"),
                    bytes as f64 / 1e6
                )
            } else {
                format!("{bytes} B")
            };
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
        self.status = match result {
            Ok(()) => self.label("已保存新文件", "File saved").into(),
            Err(e) => match e.kind() {
                io::ErrorKind::AlreadyExists => self
                    .label("文件已存在，请换个名称", "Choose a new filename")
                    .into(),
                io::ErrorKind::Interrupted => self.label("已取消", "Cancelled").into(),
                io::ErrorKind::InvalidData if self.audio => self
                    .label(
                        "无法转换，请检查音轨或格式",
                        "Check the audio track or format",
                    )
                    .into(),
                io::ErrorKind::InvalidData => self
                    .label("请选择 UTF-8 文本", "Expected UTF-8 text")
                    .into(),
                _ => e.to_string(),
            },
        };
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let hint = self.label("输入或粘贴文本…", "Type or paste text…");
        egui::Frame::new()
            .fill(Color32::WHITE)
            .stroke(egui::Stroke::new(1., Color32::LIGHT_GRAY))
            .corner_radius(6)
            .inner_margin(12)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if ui
                            .add_sized(
                                ui.available_size(),
                                egui::TextEdit::multiline(&mut self.text)
                                    .frame(false)
                                    .hint_text(hint),
                            )
                            .changed()
                        {
                            self.status.clear();
                        }
                    });
            });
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
            *self.source() = Some(path);
            if !self.audio {
                self.file_mode = true;
            }
            self.status.clear();
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(247, 249, 250))
                    .inner_margin(22),
            )
            .show(ctx, |ui| {
                let files = self.audio || self.file_mode;
                if self.audio {
                    ui.heading(RichText::new(self.label("音频转换", "Audio conversion")).strong());
                    ui.weak(self.label(
                        "自动识别格式  ·  另存为新文件",
                        "Auto-detect input  ·  Save to a new file",
                    ));
                } else {
                    ui.horizontal(|ui| {
                        ui.heading(
                            RichText::new(self.label("统一换行符", "Line endings")).strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(idle, |ui| {
                                let old = self.file_mode;
                                let file = self.label("文件", "File");
                                let text = self.label("文本", "Text");
                                ui.selectable_value(&mut self.file_mode, true, file);
                                ui.selectable_value(&mut self.file_mode, false, text);
                                if old != self.file_mode {
                                    self.status.clear();
                                }
                            });
                        });
                    });
                    ui.weak(self.label(
                        "UTF-8 文本  ·  将 CRLF 和 CR 转为 LF",
                        "UTF-8 text  ·  CRLF and CR to LF",
                    ));
                }
                let size = egui::vec2(ui.available_width(), ui.available_height() - 54.);
                ui.allocate_ui(size, |ui| {
                    ui.set_min_size(size);
                    if files {
                        ui.vertical_centered(|ui| {
                            ui.add_space((size.y * 0.5 - 60.).max(0.));
                            let name = self
                                .source()
                                .as_ref()
                                .and_then(|p| p.file_name())
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| {
                                    if self.audio {
                                        self.label("拖入音频或视频文件", "Drop audio or video here")
                                    } else {
                                        self.label("拖入一个文本文件", "Drop a text file here")
                                    }
                                    .into()
                                });
                            ui.add(egui::Label::new(name).truncate());
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(self.label("选择文件…", "Choose file…")),
                                )
                                .clicked()
                                && let Some(path) = rfd::FileDialog::new().pick_file()
                            {
                                *self.source() = Some(path);
                                self.status.clear();
                            }
                            if self.audio {
                                ui.add_enabled_ui(idle, |ui| self.audio_options(ui));
                            } else {
                                ui.weak(self.label(
                                    "另存为新文件，不覆盖原件",
                                    "Saves a new file without overwriting",
                                ));
                            }
                        });
                    } else {
                        self.editor(ui);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let action = if !idle {
                        self.label("取消", "Cancel")
                    } else if files {
                        self.label("转换并另存…", "Save as…")
                    } else {
                        self.label("转换为 LF", "Convert to LF")
                    };
                    let enabled = if self.audio {
                        self.audio_source.is_some() && self.profile().is_some()
                    } else if files {
                        self.source.is_some()
                    } else {
                        !self.text.is_empty()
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
                        } else if files {
                            self.run_file();
                            ctx.request_repaint();
                        } else {
                            match normalize(&self.text) {
                                Ok(text) => {
                                    self.text = text;
                                    self.status =
                                        self.label("已转换为 LF", "Converted to LF").into();
                                }
                                Err(e) => self.status = e.to_string(),
                            }
                        }
                    }
                    if !files {
                        if ui
                            .add_enabled(enabled, egui::Button::new(self.label("复制", "Copy")))
                            .clicked()
                        {
                            ctx.copy_text(self.text.clone());
                            self.status = self.label("已复制", "Copied").into();
                        }
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(self.label("清空", "Clear")).frame(false),
                            )
                            .clicked()
                        {
                            self.text.clear();
                            self.status.clear();
                        }
                    }
                    ui.add(egui::Label::new(&self.status).truncate())
                        .on_hover_text(&self.status);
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
    #[test]
    fn text_editor_uses_shared_converter() {
        assert_eq!(super::normalize("甲\r\n乙\r丙").unwrap(), "甲\n乙\n丙");
    }
}
