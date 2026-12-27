package org.converting;

import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;
import com.arthenica.ffmpegkit.FFmpegKit;
import com.arthenica.ffmpegkit.FFmpegKitConfig;
import com.arthenica.ffmpegkit.FFmpegSession;
import com.arthenica.ffmpegkit.ReturnCode;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

// Retained across configuration changes. Only the resumed activity listens for updates.
final class MediaJob {
    private static final String DEMUXERS = "aac,ac3,eac3,flac,flv,mp3,ogg,wav,aiff,asf,ape,wv,tta,amr,"
            + "caf,au,mpc,mpc8,mov,matroska,webm,mp4,m4a,3gp,3g2,mj2,avi,mpeg,mpegts,dts,"
            + "dsf,dsdiff,tak,alac,ac4,rm,loas,w64,sox,opus,spdif,oma,mka,mlp,truehd,"
            + "image2,image2pipe,gif,gif_pipe,apng,ico,bmp_pipe,jpeg_pipe,png_pipe,tiff_pipe,webp_pipe";

    enum Kind { AUDIO, VIDEO, IMAGE }

    static final class Format {
        final String label, extension, mime, encoder, videoEncoder, audioEncoder, muxer, extra;
        final boolean ncmNative; // NCM 无损导出：直接转写解密后的音频流（-c:a copy）

        Format(String[] row, boolean video) {
            this(row[1], row[2], row[3], video ? null : row[4], video ? row[4] : null,
                    video ? row[5] : null, video ? row[6] : row[5],
                    row.length > (video ? 7 : 6) ? row[video ? 7 : 6].trim() : "", false);
        }

        private Format(String label, String extension, String mime, String encoder,
                       String videoEncoder, String audioEncoder, String muxer, String extra,
                       boolean ncmNative) {
            this.label = label;
            this.extension = extension;
            this.mime = mime;
            this.encoder = encoder;
            this.videoEncoder = videoEncoder;
            this.audioEncoder = audioEncoder;
            this.muxer = muxer;
            this.extra = extra;
            this.ncmNative = ncmNative;
        }

        /** NCM 无损导出预设：容器由探测到的内部格式决定。 */
        static Format ncmExport(Ncm.Opened opened) {
            String ext = opened.extension.toUpperCase();
            return new Format("无损导出 " + ext, opened.extension, opened.mime, "copy", null,
                    null, opened.muxer, "", true);
        }

        @Override public String toString() { return label; }
    }

    enum Phase { NEW, PROBING, IDLE, CONVERTING, READY, PICKING, SAVING }
    final Kind kind;
    final boolean video;
    final String asset;
    final String prompt;
    Phase phase = Phase.NEW;
    String message = "";
    List<Format> formats = new ArrayList<>();
    int revision; // formats 变化时递增，UI 据此重建格式下拉框
    Uri input;
    Format output;
    Runnable listener;
    private final Context app;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile boolean cancelled;
    private volatile FFmpegSession session;
    private File result;

    MediaJob(Context context, Kind kind) {
        app = context.getApplicationContext();
        this.kind = kind;
        video = kind == Kind.VIDEO;
        asset = switch (kind) {
            case AUDIO -> "formats.tsv";
            case VIDEO -> "video-formats.tsv";
            case IMAGE -> "image-formats.tsv";
        };
        prompt = switch (kind) {
            case AUDIO -> "将提取第一条音轨";
            case VIDEO -> "将转换第一条视频轨和音轨";
            case IMAGE -> "将转换图片格式（动图取首帧）";
        };
    }

    private void update(Phase next, String text) {
        phase = next;
        message = text;
        if (listener != null) listener.run();
    }

    void probe() {
        if (phase != Phase.NEW) return;
        update(Phase.PROBING, "正在检测可用格式…");
        new Thread(() -> {
            try {
                Set<String> audioEncoders = available("-encoders", "A");
                Set<String> videoEncoders = kind == Kind.VIDEO ? available("-encoders", "V") : audioEncoders;
                Set<String> imageEncoders = kind == Kind.IMAGE ? available("-encoders", "V") : audioEncoders;
                Set<String> muxers = available("-muxers", "E", "DE");
                List<Format> supported = new ArrayList<>();
                try (BufferedReader reader = new BufferedReader(new InputStreamReader(
                        app.getAssets().open(asset), StandardCharsets.UTF_8))) {
                    String line;
                    while ((line = reader.readLine()) != null) {
                        String[] row = line.split("\t", -1);
                        if (row.length < 6) continue;
                        boolean ok;
                        if (kind == Kind.VIDEO) {
                            ok = row.length >= 7 && videoEncoders.contains(row[4])
                                    && audioEncoders.contains(row[5]) && muxers.contains(row[6]);
                        } else if (kind == Kind.IMAGE) {
                            ok = imageEncoders.contains(row[4]) && muxers.contains(row[5]);
                        } else {
                            ok = audioEncoders.contains(row[4]) && muxers.contains(row[5]);
                        }
                        if (ok) supported.add(new Format(row, video));
                    }
                }
                main.post(() -> {
                    formats = supported;
                    revision++;
                    if (formats.isEmpty()) {
                        update(Phase.IDLE, "没有可用的输出格式");
                    } else {
                        update(Phase.IDLE, prompt);
                    }
                });
            } catch (Exception | LinkageError e) {
                main.post(() -> update(Phase.IDLE, "无法加载转换组件或格式列表"));
            }
        }).start();
    }

    private static Set<String> available(String option, String... flags) throws IOException {
        FFmpegSession probe = FFmpegKit.executeWithArguments(new String[]{"-hide_banner", option});
        if (!ReturnCode.isSuccess(probe.getReturnCode())) throw new IOException();
        Set<String> names = new HashSet<>();
        for (String line : probe.getAllLogsAsString().split("\n")) {
            String[] fields = line.trim().split("\\s+", 3);
            if (fields.length < 2 || fields[1].equals("=")) continue;
            for (String flag : flags) {
                if (fields[0].startsWith(flag)) names.addAll(Arrays.asList(fields[1].split(",")));
            }
        }
        return names;
    }

    void setInput(Uri uri) {
        input = uri;
        message = prompt;
        update(Phase.IDLE, prompt);
        if (uri == null || kind != Kind.AUDIO) return;
        // 后台探测 NCM：解密探测窗口以确定内部格式，命中时在预设首位插入「无损导出」。。
        new Thread(() -> {
            List<Format> next = new ArrayList<>();
            synchronized (this) {
                next.addAll(formats);
                for (int i = next.size() - 1; i >= 0; i--) {
                    if (next.get(i).ncmNative) next.remove(i);
                }
            }
            File probe = null;
            try (InputStream in = app.getContentResolver().openInputStream(uri)) {
                if (in != null && Ncm.isNcm(in)) {
                    // 探测只需要头部与音频开头；复制前 8MB（大封面也能覆盖）。
                    probe = File.createTempFile("ncm-probe", ".ncm", app.getCacheDir());
                    try (OutputStream out = new FileOutputStream(probe)) {
                        copyLimited(in, out, 8 << 20);
                    }
                    Ncm.Opened opened = Ncm.open(probe);
                    next.add(0, Format.ncmExport(opened));
                }
            } catch (Exception | LinkageError e) {
                // 不是 NCM 或者解析失败，只保留常规预设。
            } finally {
                if (probe != null) probe.delete();
            }
            List<Format> finalNext = next;
            main.post(() -> {
                formats = finalNext;
                revision++;
                if (listener != null) listener.run();
            });
        }).start();
    }

    void convert(Format format) {
        output = format;
        cancelled = false;
        update(Phase.CONVERTING, "正在转换…");
        new Thread(() -> {
            File source = null, target = null, audioTemp = null, coverTemp = null;
            boolean success = false;
            try {
                String temp = kind == Kind.VIDEO ? "video" : kind == Kind.IMAGE ? "image" : "audio";
                source = File.createTempFile(temp + "-in", null, app.getCacheDir());
                try (InputStream in = app.getContentResolver().openInputStream(input);
                     OutputStream out = new FileOutputStream(source)) {
                    copy(in, out);
                }
                File audioInput = source;
                Ncm.Opened opened = null;
                if (Ncm.isNcm(source)) {
                    opened = Ncm.open(source);
                    audioTemp = File.createTempFile(temp + "-ncm", "." + opened.extension,
                            app.getCacheDir());
                    Ncm.decryptTo(source, opened, audioTemp, () -> cancelled);
                    audioInput = audioTemp;
                }
                target = File.createTempFile(temp + "-out", null, app.getCacheDir());
                // -y applies only to the empty private file just allocated above.
                List<String> args = new ArrayList<>(Arrays.asList("-nostdin", "-y", "-loglevel", "error",
                        "-xerror", "-abort_on", "empty_output", "-protocol_whitelist", "file",
                        "-format_whitelist", DEMUXERS, "-i", audioInput.getPath()));
                if (format.ncmNative) {
                    args.addAll(Arrays.asList("-map", "0:a:0", "-vn", "-sn", "-dn",
                            "-map_metadata", "-1", "-map_chapters", "-1", "-c:a", "copy"));
                    addTags(args, opened);
                    if (shouldEmbedCover(opened.muxer)) {
                        coverTemp = extractCover(source, opened);
                        if (coverTemp != null) {
                            args.addAll(Arrays.asList("-i", coverTemp.getPath(),
                                    "-map", "1:v:0", "-c:v", "copy", "-disposition:v:0", "attached_pic"));
                        }
                    }
                } else if (kind == Kind.VIDEO) {
                    args.addAll(Arrays.asList("-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn",
                            "-map_metadata", "-1", "-map_chapters", "-1",
                            "-c:v", format.videoEncoder, "-c:a", format.audioEncoder));
                } else if (kind == Kind.IMAGE) {
                    args.addAll(Arrays.asList("-map", "0:v:0", "-frames:v", "1", "-sn", "-dn",
                            "-map_metadata", "-1", "-map_chapters", "-1",
                            "-c:v", format.encoder));
                } else {
                    args.addAll(Arrays.asList("-map", "0:a:0", "-vn", "-sn", "-dn",
                            "-map_metadata", "-1", "-map_chapters", "-1", "-c:a", format.encoder));
                }
                if (!format.extra.isEmpty()) args.addAll(Arrays.asList(format.extra.split("\\s+")));
                args.addAll(Arrays.asList("-f",
                        format.ncmNative && opened != null ? opened.muxer : format.muxer,
                        target.getPath()));
                session = FFmpegSession.create(args.toArray(new String[0]));
                if (cancelled) throw new IOException();
                FFmpegKitConfig.ffmpegExecute(session);
                if (!ReturnCode.isSuccess(session.getReturnCode()) || target.length() == 0) throw new IOException();
                success = true;
            } catch (Exception | LinkageError e) {
                // Report failure only after releasing the session and partial files.
            } finally {
                session = null;
                if (source != null) source.delete();
                if (audioTemp != null) audioTemp.delete();
                if (coverTemp != null) coverTemp.delete();
                if (!success && target != null) target.delete();
            }
            File completed = success ? target : null;
            main.post(() -> {
                result = completed;
                if (result == null) {
                    String failure = switch (kind) {
                        case AUDIO -> "转换失败，请检查音轨、格式和可用空间";
                        case VIDEO -> "转换失败，请检查视频轨、音轨、格式和可用空间";
                        case IMAGE -> "转换失败，请检查图片格式和可用空间";
                    };
                    update(Phase.IDLE, cancelled ? "已取消" : failure);
                } else if (cancelled) {
                    discard("已取消");
                } else {
                    String done = switch (kind) {
                        case AUDIO -> "转换完成，请新建文件";
                        case VIDEO -> "转换完成，请为视频新建文件";
                        case IMAGE -> "转换完成，请为图片新建文件";
                    };
                    update(Phase.READY, done);
                }
            });
        }).start();
    }

    void cancel() {
        if (phase == Phase.CONVERTING) {
            cancelled = true;
            FFmpegSession running = session;
            if (running != null) running.cancel();
            update(Phase.CONVERTING, "正在取消…");
        } else if (phase == Phase.READY || phase == Phase.PICKING) {
            discard("已取消保存");
        }
    }

    private void discard(String text) {
        result.delete();
        result = null;
        update(Phase.IDLE, text);
    }

    void save(Uri destination) {
        if (phase != Phase.PICKING) return;
        if (destination == null) {
            cancel();
            return;
        }
        if (input.equals(destination) || !"content".equals(destination.getScheme())) {
            discard("无法保存，请新建文件");
            return;
        }
        update(Phase.SAVING, "正在保存…");
        new Thread(() -> {
            // Never open with truncation. Fail closed for pipes and unknown sizes.
            try (FileInputStream in = new FileInputStream(result);
                 ParcelFileDescriptor fd = app.getContentResolver().openFileDescriptor(destination, "rw")) {
                if (fd == null) throw new IOException();
                StructStat stat = Os.fstat(fd.getFileDescriptor());
                if (!OsConstants.S_ISREG(stat.st_mode) || stat.st_size != 0) throw new IOException();
                try (OutputStream out = new ParcelFileDescriptor.AutoCloseOutputStream(fd)) {
                    copy(in, out);
                }
            } catch (Exception e) {
                main.post(() -> discard("保存失败，请新建空文件并检查可用空间"));
                return;
            }
            main.post(() -> discard("已保存"));
        }).start();
    }

    private void copy(InputStream in, OutputStream out) throws IOException {
        if (in == null) throw new IOException();
        byte[] buffer = new byte[65536];
        int count;
        while ((count = in.read(buffer)) != -1) {
            if (cancelled) throw new IOException();
            out.write(buffer, 0, count);
        }
    }

    private static void copyLimited(InputStream in, OutputStream out, long limit) throws IOException {
        byte[] buffer = new byte[65536];
        long total = 0;
        while (total < limit) {
            int count = in.read(buffer, 0, (int) Math.min(buffer.length, limit - total));
            if (count < 0) break;
            out.write(buffer, 0, count);
            total += count;
        }
    }

    /** 无损导出时把解出的标签写进输出文件。 */
    private static void addTags(List<String> args, Ncm.Opened opened) {
        if (opened == null) return;
        addTag(args, "title", opened.title);
        addTag(args, "artist", opened.artist);
        addTag(args, "album", opened.album);
    }

    private static void addTag(List<String> args, String key, String value) {
        if (value != null && !value.isEmpty()) {
            args.addAll(Arrays.asList("-metadata", key + "=" + value));
        }
    }

    private static boolean shouldEmbedCover(String muxer) {
        return muxer.equals("mp3") || muxer.equals("flac") || muxer.equals("ipod");
    }

    /** 把 NCM 内嵌封面写到临时文件；无封面或格式未知返回 null。 */
    private File extractCover(File source, Ncm.Opened opened) {
        try {
            String[] ext = new String[1];
            byte[] cover = Ncm.cover(source, opened, ext);
            if (cover == null) return null;
            File file = File.createTempFile("ncm-cover", "." + ext[0], app.getCacheDir());
            try (OutputStream out = new FileOutputStream(file)) {
                out.write(cover);
            }
            return file;
        } catch (IOException e) {
            return null;
        }
    }
}
