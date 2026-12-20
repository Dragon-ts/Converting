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
final class AudioJob {
    private static final String DEMUXERS = "aac,ac3,eac3,flac,mp3,ogg,wav,aiff,asf,ape,wv,tta,amr,"
            + "caf,au,mpc,mpc8,mov,matroska,webm,mp4,m4a,3gp,3g2,mj2,flv,avi,mpeg,mpegts,dts,"
            + "dsf,dsdiff,tak,alac,ac4,rm,loas,w64,sox,opus,spdif,oma,mka,mlp,truehd";

    static final class Format {
        final String label, extension, mime, encoder, muxer, extra;

        Format(String[] row) {
            label = row[1];
            extension = row[2];
            mime = row[3];
            encoder = row[4];
            muxer = row[5];
            extra = row.length > 6 ? row[6].trim() : "";
        }

        @Override public String toString() { return label; }
    }

    enum Phase { NEW, PROBING, IDLE, CONVERTING, READY, PICKING, SAVING }
    Phase phase = Phase.NEW;
    String message = "";
    List<Format> formats = new ArrayList<>();
    Uri input;
    Format output;
    Runnable listener;
    private final Context app;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile boolean cancelled;
    private volatile FFmpegSession session;
    private File result;

    AudioJob(Context context) {
        app = context.getApplicationContext();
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
                Set<String> encoders = available("-encoders", "A");
                Set<String> muxers = available("-muxers", "E", "DE");
                List<Format> supported = new ArrayList<>();
                try (BufferedReader reader = new BufferedReader(new InputStreamReader(
                        app.getAssets().open("formats.tsv"), StandardCharsets.UTF_8))) {
                    String line;
                    while ((line = reader.readLine()) != null) {
                        String[] row = line.split("\t", -1);
                        if (row.length >= 6 && encoders.contains(row[4]) && muxers.contains(row[5])) {
                            supported.add(new Format(row));
                        }
                    }
                }
                main.post(() -> {
                    formats = supported;
                    update(Phase.IDLE, formats.isEmpty() ? "没有可用的输出格式" : "将提取第一条音轨");
                });
            } catch (Exception | LinkageError e) {
                main.post(() -> update(Phase.IDLE, "无法加载音频组件或格式列表"));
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

    void convert(Format format) {
        output = format;
        cancelled = false;
        update(Phase.CONVERTING, "正在转换…");
        new Thread(() -> {
            File source = null, target = null;
            boolean success = false;
            try {
                source = File.createTempFile("audio-in", null, app.getCacheDir());
                try (InputStream in = app.getContentResolver().openInputStream(input);
                     OutputStream out = new FileOutputStream(source)) {
                    copy(in, out);
                }
                target = File.createTempFile("audio-out", null, app.getCacheDir());
                // -y applies only to the empty private file just allocated above.
                List<String> args = new ArrayList<>(Arrays.asList("-nostdin", "-y", "-loglevel", "error",
                        "-xerror", "-abort_on", "empty_output", "-protocol_whitelist", "file", "-format_whitelist", DEMUXERS, "-i", source.getPath(),
                        "-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1", "-c:a", format.encoder));
                if (!format.extra.isEmpty()) args.addAll(Arrays.asList(format.extra.split("\\s+")));
                args.addAll(Arrays.asList("-f", format.muxer, target.getPath()));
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
                if (!success && target != null) target.delete();
            }
            File completed = success ? target : null;
            main.post(() -> {
                result = completed;
                if (result == null) {
                    update(Phase.IDLE, cancelled ? "已取消" : "转换失败，请检查音轨、格式和可用空间");
                } else if (cancelled) {
                    discard("已取消");
                } else {
                    update(Phase.READY, "转换完成，请新建文件");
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
}
