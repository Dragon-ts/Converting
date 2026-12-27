package org.converting;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Spinner;
import android.widget.TextView;

public final class MainActivity extends Activity {
    private static final int OPEN_AUDIO = 1, CREATE_AUDIO = 2, OPEN_VIDEO = 3, CREATE_VIDEO = 4,
            OPEN_IMAGE = 5, CREATE_IMAGE = 6;

    private MediaJob audio, video, image;
    private Page audioPage, videoPage, imagePage;
    private Retained retained;
    private int accent, muted;

    private static final class Page {
        final MediaJob job;
        final ScrollView view;
        final TextView status, filename;
        final Spinner formats;
        final Button pick, start, cancel;
    int shownRevision = -1; // 已展示的 formats revision，变化时重建下拉框
        final LinearLayout previewPanel;
        final Button previewPlay;
        final SeekBar previewSeek;
        final TextView previewTime;
        final int openCode, createCode;

        Page(MediaJob job, ScrollView view, TextView status, TextView filename, Spinner formats,
             Button pick, Button start, Button cancel, LinearLayout previewPanel,
             Button previewPlay, SeekBar previewSeek, TextView previewTime,
             int openCode, int createCode) {
            this.job = job;
            this.view = view;
            this.status = status;
            this.filename = filename;
            this.formats = formats;
            this.pick = pick;
            this.start = start;
            this.cancel = cancel;
            this.previewPanel = previewPanel;
            this.previewPlay = previewPlay;
            this.previewSeek = previewSeek;
            this.previewTime = previewTime;
            this.openCode = openCode;
            this.createCode = createCode;
        }
    }

    private static final class Retained {
        final MediaJob audio, video, image;
        final AudioPreview preview;

        Retained(MainActivity activity) {
            audio = new MediaJob(activity, MediaJob.Kind.AUDIO);
            video = new MediaJob(activity, MediaJob.Kind.VIDEO);
            image = new MediaJob(activity, MediaJob.Kind.IMAGE);
            preview = new AudioPreview(activity);
        }
    }

    @Override
    protected void onCreate(Bundle state) {
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        if (dark) setTheme(android.R.style.Theme_Material_NoActionBar);
        super.onCreate(state);
        int page = dark ? 0xff121716 : 0xfff5f7f6;
        int ink = dark ? 0xffedf4f1 : 0xff182722;
        muted = dark ? 0xffa5b5af : 0xff61716b;
        accent = dark ? 0xff8adac1 : 0xff176854;
        int soft = dark ? 0xff263e36 : 0xffe0efe9;

        Retained previous = (Retained) getLastNonConfigurationInstance();
        retained = previous != null ? previous : new Retained(this);
        audio = retained.audio;
        video = retained.video;
        image = retained.image;

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(page);
        configureWindow(root, dark, page);

        audioPage = buildPage(audio, "音频转换", "选择音频或视频",
                OPEN_AUDIO, CREATE_AUDIO, page, ink, accent, soft);
        videoPage = buildPage(video, "视频转换", "选择视频",
                OPEN_VIDEO, CREATE_VIDEO, page, ink, accent, soft);
        imagePage = buildPage(image, "图片转换", "选择图片",
                OPEN_IMAGE, CREATE_IMAGE, page, ink, accent, soft);
        retained.preview.attach(audioPage.previewSeek, audioPage.previewPlay,
                audioPage.previewTime);
        root.addView(audioPage.view, new LinearLayout.LayoutParams(-1, 0, 1));
        root.addView(videoPage.view, new LinearLayout.LayoutParams(-1, 0, 1));
        root.addView(imagePage.view, new LinearLayout.LayoutParams(-1, 0, 1));

        LinearLayout nav = new LinearLayout(this);
        Button audioTab = button("音频", accent, page);
        Button videoTab = button("视频", accent, page);
        Button imageTab = button("图片", accent, page);
        nav.addView(audioTab, new LinearLayout.LayoutParams(0, -1, 1));
        nav.addView(videoTab, new LinearLayout.LayoutParams(0, -1, 1));
        nav.addView(imageTab, new LinearLayout.LayoutParams(0, -1, 1));
        LinearLayout.LayoutParams bar = new LinearLayout.LayoutParams(-1, dp(48));
        bar.topMargin = dp(8);
        root.addView(nav, bar);
        audioTab.setOnClickListener(v -> showPage(audioPage, audioTab, videoTab, imageTab));
        videoTab.setOnClickListener(v -> showPage(videoPage, audioTab, videoTab, imageTab));
        imageTab.setOnClickListener(v -> showPage(imagePage, audioTab, videoTab, imageTab));
        setContentView(root);
        String selected = state != null ? state.getString("page", "audio") : "audio";
        Page initial = "video".equals(selected) ? videoPage
                : "image".equals(selected) ? imagePage : audioPage;
        showPage(initial, audioTab, videoTab, imageTab);
    }

    private Page buildPage(MediaJob job, String title, String pickLabel, int openCode, int createCode,
                           int page, int ink, int inkContrast, int soft) {
        ScrollView view = new ScrollView(this);
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        view.addView(panel);

        TextView heading = new TextView(this);
        heading.setText(title);
        heading.setTextColor(ink);
        heading.setTypeface(Typeface.DEFAULT_BOLD);
        heading.setTextSize(24);
        heading.setPadding(0, dp(12), 0, dp(6));
        panel.addView(heading);

        TextView suffix = new TextView(this);
        String suffixText;
        if (job.kind == MediaJob.Kind.VIDEO) {
            suffixText = "输入后缀：mp4、mkv、webm、mov、avi、flv、mpg、ts、wmv、3gp、vob、ogv 等常见视频文件";
        } else if (job.kind == MediaJob.Kind.IMAGE) {
            suffixText = "输入后缀：png、jpg、jpeg、webp、bmp、gif、tif、tiff、ico";
        } else {
            suffixText = "输入后缀：mp3、flac、wav、m4a、opus、ogg、aac、aiff、wma、wv、ac3、eac3、caf、au、amr；也可读取视频音轨；支持网易云音乐 .ncm 加密格式";
        }
        suffix.setText(suffixText);
        suffix.setTextColor(muted);
        suffix.setTextSize(12);
        suffix.setPadding(0, 0, 0, dp(12));
        panel.addView(suffix, -1, -2);

        Button pick = button(pickLabel, accent, soft);
        panel.addView(pick, -1, dp(50));

        TextView filename = new TextView(this);
        filename.setTextColor(muted);
        filename.setPadding(0, dp(12), 0, dp(24));
        panel.addView(filename);

        LinearLayout previewPanel = null;
        Button previewPlay = null;
        SeekBar previewSeek = null;
        TextView previewTime = null;
        if (job.kind == MediaJob.Kind.AUDIO) {
            previewPanel = new LinearLayout(this);
            previewPanel.setOrientation(LinearLayout.VERTICAL);
            previewPanel.setBackground(rounded(soft));
            previewPanel.setPadding(dp(12), dp(10), dp(12), dp(10));
            previewPanel.setVisibility(View.GONE);
            LinearLayout previewRow = new LinearLayout(this);
            previewRow.setOrientation(LinearLayout.HORIZONTAL);
            previewRow.setGravity(Gravity.CENTER_VERTICAL);
            previewPlay = button("播放", page, accent);
            previewPlay.setTextSize(14);
            previewRow.addView(previewPlay, new LinearLayout.LayoutParams(dp(76), dp(44)));
            previewSeek = new SeekBar(this);
            previewSeek.setMax(1000);
            previewSeek.setContentDescription("预览进度");
            previewSeek.setPadding(0, dp(8), 0, dp(8));
            LinearLayout.LayoutParams seekParams = new LinearLayout.LayoutParams(0, dp(44), 1);
            seekParams.leftMargin = dp(12);
            previewRow.addView(previewSeek, seekParams);
            previewPanel.addView(previewRow, new LinearLayout.LayoutParams(-1, -2));
            previewTime = new TextView(this);
            previewTime.setTextColor(muted);
            previewTime.setTextSize(12);
            previewTime.setPadding(0, dp(4), 0, 0);
            previewPanel.addView(previewTime, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams previewParams = new LinearLayout.LayoutParams(-1, -2);
            previewParams.bottomMargin = dp(16);
            panel.addView(previewPanel, previewParams);
        }

        TextView label = new TextView(this);
        label.setText("输出格式");
        label.setTextColor(ink);
        panel.addView(label);

        Spinner formats = new Spinner(this);
        formats.setId(android.R.id.list);
        formats.setContentDescription("输出格式");
        panel.addView(formats, -1, dp(54));

        LinearLayout controls = new LinearLayout(this);
        Button cancel = button("取消", muted, page);
        Button start = button("转换", inkContrast, accent);
        controls.addView(cancel, new LinearLayout.LayoutParams(0, -1, 1));
        controls.addView(start, new LinearLayout.LayoutParams(0, -1, 2));
        panel.addView(controls, -1, dp(50));

        TextView status = new TextView(this);
        status.setTextColor(muted);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        status.setPadding(0, dp(14), 0, dp(14));
        panel.addView(status);

        Page result = new Page(job, view, status, filename, formats, pick, start, cancel,
                previewPanel, previewPlay, previewSeek, previewTime, openCode, createCode);
        if (previewPanel != null) {
            previewPlay.setOnClickListener(v -> retained.preview.toggle());
            previewSeek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
                @Override public void onProgressChanged(SeekBar bar, int progress, boolean fromUser) {
                    if (fromUser) retained.preview.dragTo(progress);
                }

                @Override public void onStartTrackingTouch(SeekBar bar) {
                    retained.preview.beginSeek();
                }

                @Override public void onStopTrackingTouch(SeekBar bar) {
                    retained.preview.endSeek(bar.getProgress());
                }
            });
        }
        pick.setOnClickListener(v -> {
            if (job.phase == MediaJob.Phase.IDLE && job.formats.isEmpty()) {
                job.phase = MediaJob.Phase.NEW;
                job.message = "";
                job.probe();
                return;
            }
            try {
                startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), result.openCode);
            } catch (ActivityNotFoundException e) {
                result.status.setText("没有可用的文件选择器");
            }
        });
        start.setOnClickListener(v -> {
            MediaJob.Format format = (MediaJob.Format) formats.getSelectedItem();
            if (format != null) job.convert(format);
        });
        cancel.setOnClickListener(v -> job.cancel());
        return result;
    }

    private void showPage(Page target, Button audioTab, Button videoTab, Button imageTab) {
        if (target != audioPage) retained.preview.pause();
        audioPage.view.setVisibility(target == audioPage ? View.VISIBLE : View.GONE);
        videoPage.view.setVisibility(target == videoPage ? View.VISIBLE : View.GONE);
        imagePage.view.setVisibility(target == imagePage ? View.VISIBLE : View.GONE);
        styleTab(audioTab, target == audioPage);
        styleTab(videoTab, target == videoPage);
        styleTab(imageTab, target == imagePage);
        target.job.probe();
    }

    private void styleTab(Button tab, boolean active) {
        tab.setSelected(active);
        tab.setTextColor(active ? accent : muted);
        tab.setTypeface(active ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        String page = imagePage.view.getVisibility() == View.VISIBLE ? "image"
                : videoPage.view.getVisibility() == View.VISIBLE ? "video" : "audio";
        state.putString("page", page);
        super.onSaveInstanceState(state);
    }

    @Override public Object onRetainNonConfigurationInstance() { return retained; }

    @Override protected void onResume() {
        super.onResume();
        audio.listener = () -> refresh(audioPage);
        video.listener = () -> refresh(videoPage);
        image.listener = () -> refresh(imagePage);
        refresh(audioPage);
        refresh(videoPage);
        refresh(imagePage);
    }

    @Override protected void onPause() {
        audio.listener = null;
        video.listener = null;
        image.listener = null;
        retained.preview.pause();
        super.onPause();
    }

    @Override protected void onDestroy() {
        if (!isChangingConfigurations()) {
            retained.preview.release();
            audio.cancel();
            video.cancel();
            image.cancel();
        } else {
            retained.preview.detach();
        }
        super.onDestroy();
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if ((request == OPEN_AUDIO || request == OPEN_VIDEO || request == OPEN_IMAGE) && uri != null
                && "content".equals(uri.getScheme())) {
            MediaJob job;
            Page page;
            if (request == OPEN_AUDIO) {
                job = audio;
                page = audioPage;
            } else if (request == OPEN_VIDEO) {
                job = video;
                page = videoPage;
            } else {
                job = image;
                page = imagePage;
            }
            job.setInput(uri);
            refresh(page);
        } else if (request == CREATE_AUDIO) {
            audio.save(uri);
        } else if (request == CREATE_VIDEO) {
            video.save(uri);
        } else if (request == CREATE_IMAGE) {
            image.save(uri);
        }
    }

    private void syncPreview() {
        Uri input = audio.input;
        retained.preview.setSource(input);
        audioPage.previewPanel.setVisibility(input == null ? View.GONE : View.VISIBLE);
    }

    private void refresh(Page page) {
        if (isFinishing() || isDestroyed()) return;
        if (page == audioPage) syncPreview();
        MediaJob job = page.job;
        if (!job.formats.isEmpty() && page.shownRevision != job.revision) {
            ArrayAdapter<MediaJob.Format> adapter = new ArrayAdapter<>(this,
                    android.R.layout.simple_spinner_item, job.formats);
            adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
            page.formats.setAdapter(adapter);
            page.shownRevision = job.revision;
        }
        boolean idle = job.phase == MediaJob.Phase.IDLE;
        boolean ready = idle && !job.formats.isEmpty();
        page.filename.setText(job.input == null ? "未选择文件" : job.input.getLastPathSegment());
        String pick;
        if (idle && job.formats.isEmpty()) {
            pick = "重试";
        } else if (job.kind == MediaJob.Kind.VIDEO) {
            pick = "选择视频";
        } else if (job.kind == MediaJob.Kind.IMAGE) {
            pick = "选择图片";
        } else {
            pick = "选择音频或视频";
        }
        page.pick.setText(pick);
        page.pick.setEnabled(idle);
        page.formats.setEnabled(ready);
        page.start.setEnabled(ready && job.input != null);
        page.cancel.setEnabled(job.phase == MediaJob.Phase.CONVERTING);
        for (Button button : new Button[]{page.pick, page.start, page.cancel}) {
            button.setAlpha(button.isEnabled() ? 1f : 0.45f);
        }
        page.status.setText(job.message);
        if (job.phase == MediaJob.Phase.READY && job.listener != null) {
            job.phase = MediaJob.Phase.PICKING;
            try {
                startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType(job.output.mime)
                        .putExtra(Intent.EXTRA_TITLE, "converted." + job.output.extension),
                        page.createCode);
            } catch (ActivityNotFoundException e) {
                job.cancel();
                page.status.setText("没有可用的文件选择器");
            }
        }
    }

    private void configureWindow(View layout, boolean dark, int page) {
        Window window = getWindow();
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                | WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
        window.setStatusBarColor(page);
        if (dark || Build.VERSION.SDK_INT >= 26) window.setNavigationBarColor(page);
        if (!dark) {
            int flags = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            if (Build.VERSION.SDK_INT >= 26) flags |= View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
            window.getDecorView().setSystemUiVisibility(flags);
        }
        int side = dp(18), vertical = dp(12);
        layout.setPadding(side, vertical, side, vertical);
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false);
            layout.setOnApplyWindowInsetsListener((view, insets) -> {
                android.graphics.Insets safe = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                view.setPadding(side + safe.left, vertical + safe.top,
                        side + safe.right, vertical + safe.bottom);
                return insets;
            });
        }
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable rounded(int color) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(14));
        return shape;
    }

    private Button button(String label, int text, int fill) {
        Button button = new Button(this);
        button.setText(label);
        button.setTextSize(15);
        button.setTextColor(text);
        button.setPadding(0, 0, 0, 0);
        button.setStateListAnimator(null);
        button.setBackground(new RippleDrawable(ColorStateList.valueOf(0x28888888), rounded(fill), null));
        return button;
    }
}
