package org.converting;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.widget.Button;
import android.widget.SeekBar;
import android.widget.TextView;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Locale;
import java.util.Objects;

// Retained across configuration changes. Views always belong to the current activity.
final class AudioPreview {
    private static final int SEEK_MAX = 1000;
    private static final long REFRESH_MS = 200;

    private enum State { IDLE, PREPARING, READY, FAILED }

    private final Context app;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private MediaPlayer player;
    private Uri source;
    private File ncmTemp;
    private State state = State.IDLE;
    private int duration;
    private int position;
    private boolean playing;
    private boolean dragging;
    private int dragProgress;
    private boolean resumeAfterSeek;
    private SeekBar seek;
    private Button play;
    private TextView time;

    private final Runnable ticker = new Runnable() {
        @Override public void run() {
            handler.removeCallbacks(this);
            if (player == null || state != State.READY) return;
            if (!dragging) {
                position = clampPosition(player.getCurrentPosition());
                render();
            }
            if (playing && !dragging) handler.postDelayed(this, REFRESH_MS);
        }
    };

    AudioPreview(Context context) {
        app = context.getApplicationContext() != null
                ? context.getApplicationContext() : context;
    }

    void attach(SeekBar seekBar, Button playButton, TextView timeView) {
        seek = seekBar;
        play = playButton;
        time = timeView;
        render();
        startTicker();
    }

    void detach() {
        handler.removeCallbacks(ticker);
        dragging = false;
        resumeAfterSeek = false;
        seek = null;
        play = null;
        time = null;
    }

    void setSource(Uri uri) {
        if (Objects.equals(uri, source)) {
            render();
            return;
        }
        releasePlayer();
        cleanupNcmTemp();
        source = uri;
        duration = 0;
        position = 0;
        dragging = false;
        resumeAfterSeek = false;
        if (uri == null) {
            state = State.IDLE;
            render();
            return;
        }
        state = State.PREPARING;
        render();
        // NCM 需要先解密到缓存文件，MediaPlayer 才能播放；探测与解密都在后台线程。
        new Thread(() -> {
            File temp = null;
            try (InputStream in = app.getContentResolver().openInputStream(uri)) {
                if (in != null && Ncm.isNcm(in)) {
                    File copy = File.createTempFile("ncm-preview", ".ncm", app.getCacheDir());
                    try (OutputStream out = new FileOutputStream(copy)) {
                        byte[] buffer = new byte[65536];
                        int count;
                        while ((count = in.read(buffer)) != -1) out.write(buffer, 0, count);
                    }
                    Ncm.Opened opened = Ncm.open(copy);
                    temp = File.createTempFile("ncm-preview-out", "." + opened.extension,
                            app.getCacheDir());
                    Ncm.decryptTo(copy, opened, temp, () -> false);
                    copy.delete();
                }
            } catch (Exception e) {
                if (temp != null) temp.delete();
                temp = null;
            }
            File decrypted = temp;
            handler.post(() -> {
                if (!Objects.equals(uri, source)) {
                    if (decrypted != null) decrypted.delete();
                    return;
                }
                ncmTemp = decrypted;
                prepare(decrypted != null ? Uri.fromFile(decrypted) : uri);
            });
        }).start();
    }

    private void prepare(Uri dataSource) {
        try {
            MediaPlayer mp = new MediaPlayer();
            player = mp;
            mp.setAudioAttributes(new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build());
            mp.setOnPreparedListener(p -> {
                if (p != player) return;
                state = State.READY;
                duration = Math.max(0, p.getDuration());
                position = 0;
                playing = false;
                dragging = false;
                render();
            });
            mp.setOnCompletionListener(p -> {
                if (p != player) return;
                playing = false;
                dragging = false;
                position = duration;
                render();
                startTicker();
            });
            mp.setOnErrorListener((p, what, extra) -> {
                if (p != player) return true;
                fail();
                return true;
            });
            mp.setDataSource(app, dataSource);
            mp.prepareAsync();
        } catch (Exception e) {
            fail();
        }
    }

    private void cleanupNcmTemp() {
        if (ncmTemp != null) {
            ncmTemp.delete();
            ncmTemp = null;
        }
    }

    void toggle() {
        if (state != State.READY || player == null) return;
        if (playing) {
            player.pause();
            playing = false;
            render();
            startTicker();
            return;
        }
        if (duration > 0 && position >= duration) {
            player.seekTo(0);
            position = 0;
        }
        player.start();
        playing = true;
        render();
        startTicker();
    }

    void pause() {
        if (player != null && state == State.READY && playing) {
            player.pause();
            playing = false;
            render();
            startTicker();
        }
    }

    void beginSeek() {
        if (state != State.READY || duration <= 0) return;
        dragging = true;
        dragProgress = progressFromPosition(position);
        resumeAfterSeek = playing;
        if (playing && player != null) {
            player.pause();
            playing = false;
        }
        render();
        startTicker();
    }

    void dragTo(int progress) {
        if (state != State.READY || duration <= 0) return;
        dragging = true;
        dragProgress = Math.max(0, Math.min(SEEK_MAX, progress));
        render();
    }

    void endSeek(int progress) {
        if (state != State.READY || duration <= 0 || player == null) {
            dragging = false;
            render();
            return;
        }
        dragProgress = Math.max(0, Math.min(SEEK_MAX, progress));
        dragging = false;
        position = (int) ((long) dragProgress * duration / SEEK_MAX);
        player.seekTo(position);
        boolean resume = resumeAfterSeek && position < duration;
        resumeAfterSeek = false;
        if (resume) {
            player.start();
            playing = true;
        } else {
            playing = false;
        }
        render();
        startTicker();
    }

    void release() {
        detach();
        releasePlayer();
        cleanupNcmTemp();
        source = null;
        state = State.IDLE;
        duration = 0;
        position = 0;
        dragging = false;
        resumeAfterSeek = false;
    }

    private void startTicker() {
        handler.removeCallbacks(ticker);
        if (playing && !dragging && state == State.READY) {
            handler.postDelayed(ticker, REFRESH_MS);
        }
    }

    private void fail() {
        handler.removeCallbacks(ticker);
        MediaPlayer old = player;
        player = null;
        if (old != null) {
            old.setOnPreparedListener(null);
            old.setOnCompletionListener(null);
            old.setOnErrorListener(null);
            try {
                old.release();
            } catch (Exception ignored) {
            }
        }
        state = State.FAILED;
        playing = false;
        dragging = false;
        resumeAfterSeek = false;
        duration = 0;
        position = 0;
        render();
    }

    private void releasePlayer() {
        handler.removeCallbacks(ticker);
        MediaPlayer old = player;
        player = null;
        playing = false;
        if (old != null) {
            old.setOnPreparedListener(null);
            old.setOnCompletionListener(null);
            old.setOnErrorListener(null);
            try {
                old.reset();
            } catch (Exception ignored) {
            }
            try {
                old.release();
            } catch (Exception ignored) {
            }
        }
    }

    private int clampPosition(int value) {
        if (duration <= 0) return Math.max(0, value);
        return Math.max(0, Math.min(value, duration));
    }

    private int progressFromPosition(int value) {
        if (duration <= 0) return 0;
        return Math.max(0, Math.min(SEEK_MAX,
                Math.round((float) value * SEEK_MAX / duration)));
    }

    private void render() {
        if (seek == null || play == null || time == null) return;
        boolean ready = state == State.READY;
        play.setEnabled(ready);
        play.setAlpha(ready ? 1f : 0.45f);
        if (state == State.PREPARING) {
            play.setText("加载中");
            seek.setEnabled(false);
            seek.setProgress(0);
            time.setText("正在准备预览…");
        } else if (state == State.FAILED) {
            play.setText("播放");
            seek.setEnabled(false);
            seek.setProgress(0);
            time.setText("无法预览此文件");
        } else if (!ready) {
            play.setText("播放");
            seek.setEnabled(false);
            seek.setProgress(0);
            time.setText("");
        } else {
            play.setText(playing ? "暂停" : "播放");
            seek.setEnabled(duration > 0);
            int shown = dragging ? dragProgress : position;
            seek.setProgress(duration > 0 ? progressFromPosition(shown) : 0);
            time.setText(formatTime(dragging ? dragPositionMs() : position)
                    + " / " + formatTime(duration));
        }
    }

    private int dragPositionMs() {
        if (duration <= 0) return 0;
        return (int) ((long) dragProgress * duration / SEEK_MAX);
    }

    private static String formatTime(int millis) {
        long seconds = Math.max(0, millis / 1000);
        long hours = seconds / 3600;
        long minutes = seconds % 3600 / 60;
        long secs = seconds % 60;
        if (hours > 0) return String.format(Locale.US, "%d:%02d:%02d", hours, minutes, secs);
        return String.format(Locale.US, "%d:%02d", minutes, secs);
    }
}
