package org.converting;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.net.Uri;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("converting_android");
    }

    private static native boolean normalizeLf(int fd);

    private EditText editor;
    private TextView status;
    private Button clear, copy, convert;
    private boolean busy;
    private static final int OPEN = 1, CREATE = 2;
    private AudioJob audio;
    private ScrollView audioPage;
    private TextView audioStatus, filename;
    private Spinner formats;
    private Button pick, start, cancel;

    @Override
    protected void onCreate(Bundle state) {
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        if (dark) setTheme(android.R.style.Theme_Material_NoActionBar);
        super.onCreate(state);
        int page = dark ? 0xff121716 : 0xfff5f7f6;
        int surface = dark ? 0xff1c2321 : 0xffffffff;
        int ink = dark ? 0xffedf4f1 : 0xff182722;
        int muted = dark ? 0xffa5b5af : 0xff61716b;
        int accent = dark ? 0xff8adac1 : 0xff176854;
        int soft = dark ? 0xff263e36 : 0xffe0efe9;

        TextView title = new TextView(this);
        title.setText("换行符转换");
        title.setTextSize(24);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setTextColor(ink);
        title.setPadding(0, dp(12), 0, dp(18));

        LinearLayout layout = new LinearLayout(this) {
            @Override
            protected void onMeasure(int width, int height) {
                // Leave room for editing when the landscape keyboard is open.
                int available = MeasureSpec.getSize(height) - getPaddingTop() - getPaddingBottom();
                title.setVisibility(available < dp(280) ? GONE : VISIBLE);
                super.onMeasure(width, height);
            }
        };
        layout.setOrientation(LinearLayout.VERTICAL);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(page);
        configureWindow(root, dark, page);
        root.addView(layout, new LinearLayout.LayoutParams(-1, 0, 1));
        layout.addView(title);

        editor = new EditText(this);
        editor.setId(android.R.id.edit);
        editor.setHint("输入或粘贴文本");
        editor.setTextColor(ink);
        editor.setHintTextColor(muted);
        editor.setTextSize(17);
        editor.setLineSpacing(0, 1.18f);
        editor.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        editor.setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        editor.setGravity(Gravity.TOP | Gravity.START);
        editor.setVerticalScrollBarEnabled(true);
        editor.setPadding(dp(16), dp(14), dp(16), dp(14));
        GradientDrawable panel = rounded(surface);
        panel.setStroke(dp(1), dark ? 0xff35413d : 0xffdce5e1);
        editor.setBackground(panel);
        layout.addView(editor, new LinearLayout.LayoutParams(-1, 0, 1));

        status = new TextView(this);
        status.setTextSize(13);
        status.setTextColor(muted);
        status.setPadding(dp(2), dp(9), 0, dp(12));
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        layout.addView(status);

        LinearLayout actions = new LinearLayout(this);
        clear = button("清空", muted, page);
        copy = button("复制", accent, soft);
        convert = button("转为 LF", dark ? 0xff10382c : 0xffffffff, accent);
        actions.addView(clear, new LinearLayout.LayoutParams(0, -1, 1));
        LinearLayout.LayoutParams middle = new LinearLayout.LayoutParams(0, -1, 1);
        middle.setMargins(dp(8), 0, dp(12), 0);
        actions.addView(copy, middle);
        actions.addView(convert, new LinearLayout.LayoutParams(0, -1, 1.7f));
        layout.addView(actions, new LinearLayout.LayoutParams(-1, dp(50)));
        audioPage = new ScrollView(this);
        root.addView(audioPage, new LinearLayout.LayoutParams(-1, 0, 1));
        LinearLayout panelAudio = new LinearLayout(this);
        panelAudio.setOrientation(LinearLayout.VERTICAL);
        audioPage.addView(panelAudio);
        audioStatus = new TextView(this);
        audioStatus.setTextColor(muted);
        audioStatus.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        audioStatus.setPadding(0, dp(14), 0, dp(14));
        if (Build.VERSION.SDK_INT >= 24) {
            audio = (AudioJob) getLastNonConfigurationInstance();
            if (audio == null) audio = new AudioJob(this);
            TextView heading = new TextView(this);
            heading.setText("音频转换");
            heading.setTextColor(ink);
            heading.setTypeface(Typeface.DEFAULT_BOLD);
            heading.setTextSize(24);
            heading.setPadding(0, dp(12), 0, dp(18));
            panelAudio.addView(heading);
            pick = button("选择音频或视频", accent, soft);
            panelAudio.addView(pick, -1, dp(50));
            filename = new TextView(this);
            filename.setTextColor(muted);
            filename.setPadding(0, dp(12), 0, dp(24));
            panelAudio.addView(filename);
            TextView label = new TextView(this);
            label.setText("输出格式");
            label.setTextColor(ink);
            panelAudio.addView(label);
            formats = new Spinner(this);
            formats.setId(android.R.id.list);
            formats.setContentDescription("输出格式");
            panelAudio.addView(formats, -1, dp(54));
            LinearLayout controls = new LinearLayout(this);
            cancel = button("取消", muted, page);
            start = button("转换", dark ? 0xff10382c : 0xffffffff, accent);
            controls.addView(cancel, new LinearLayout.LayoutParams(0, -1, 1));
            controls.addView(start, new LinearLayout.LayoutParams(0, -1, 2));
            panelAudio.addView(controls, -1, dp(50));
            pick.setOnClickListener(v -> {
                try {
                    startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                            .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), OPEN);
                } catch (android.content.ActivityNotFoundException e) {
                    audioStatus.setText("没有可用的文件选择器");
                }
            });
            start.setOnClickListener(v -> audio.convert((AudioJob.Format) formats.getSelectedItem()));
            cancel.setOnClickListener(v -> audio.cancel());
            refreshAudio();
        } else {
            audioStatus.setText("音频转换需要 Android 7.0 或更高版本，文本转换仍可使用。");
        }
        panelAudio.addView(audioStatus);

        LinearLayout nav = new LinearLayout(this);
        Button textTab = button("文本", accent, page);
        Button audioTab = button("音频", accent, page);
        nav.addView(textTab, new LinearLayout.LayoutParams(0, -1, 1));
        nav.addView(audioTab, new LinearLayout.LayoutParams(0, -1, 1));
        LinearLayout.LayoutParams bar = new LinearLayout.LayoutParams(-1, dp(48));
        bar.topMargin = dp(8);
        root.addView(nav, bar);
        View.OnClickListener switchTab = tab -> {
            boolean showAudio = tab == audioTab;
            layout.setVisibility(showAudio ? View.GONE : View.VISIBLE);
            audioPage.setVisibility(showAudio ? View.VISIBLE : View.GONE);
            textTab.setSelected(!showAudio);
            audioTab.setSelected(showAudio);
            textTab.setTextColor(showAudio ? muted : accent);
            audioTab.setTextColor(showAudio ? accent : muted);
            textTab.setTypeface(showAudio ? Typeface.DEFAULT : Typeface.DEFAULT_BOLD);
            audioTab.setTypeface(showAudio ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
            if (showAudio) {
                getSystemService(InputMethodManager.class).hideSoftInputFromWindow(editor.getWindowToken(), 0);
                if (audio != null) audio.probe();
            }
        };
        textTab.setOnClickListener(switchTab);
        audioTab.setOnClickListener(switchTab);
        setContentView(root);
        switchTab.onClick(state != null && state.getBoolean("audio") ? audioTab : textTab);

        editor.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) {}
            public void afterTextChanged(Editable s) {
                updateActions();
            }
        });
        clear.setOnClickListener(view -> {
            editor.getText().clear();
            status.setText("已清空");
            editor.requestFocus();
            getSystemService(InputMethodManager.class).showSoftInput(editor, 0);
        });
        copy.setOnClickListener(view -> {
            getSystemService(ClipboardManager.class).setPrimaryClip(
                    ClipData.newPlainText("文本", editor.getText().toString()));
            status.setText("已复制到剪贴板");
        });
        convert.setOnClickListener(view -> convertText());
        updateActions();
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putBoolean("audio", audioPage.getVisibility() == View.VISIBLE);
        super.onSaveInstanceState(state);
    }

    @Override public Object onRetainNonConfigurationInstance() { return audio; }

    @Override protected void onResume() {
        super.onResume();
        if (audio != null) {
            audio.listener = this::refreshAudio;
            refreshAudio();
        }
    }

    @Override protected void onPause() {
        if (audio != null) audio.listener = null;
        super.onPause();
    }

    @Override protected void onDestroy() {
        if (audio != null && !isChangingConfigurations()) audio.cancel();
        super.onDestroy();
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (audio == null) return;
        Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if (request == OPEN && uri != null && "content".equals(uri.getScheme())) {
            audio.input = uri;
            audio.message = "将提取第一条音轨";
        } else if (request == CREATE) {
            audio.save(uri);
        }
    }

    private void refreshAudio() {
        if (isFinishing() || isDestroyed()) return;
        if (formats.getAdapter() == null && !audio.formats.isEmpty()) {
            ArrayAdapter<AudioJob.Format> adapter = new ArrayAdapter<>(this,
                    android.R.layout.simple_spinner_item, audio.formats);
            adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
            formats.setAdapter(adapter);
        }
        boolean idle = audio.phase == AudioJob.Phase.IDLE && !audio.formats.isEmpty();
        filename.setText(audio.input == null ? "未选择文件" : audio.input.getLastPathSegment());
        pick.setEnabled(idle);
        formats.setEnabled(idle);
        start.setEnabled(idle && audio.input != null);
        cancel.setEnabled(audio.phase == AudioJob.Phase.CONVERTING);
        for (Button button : new Button[]{pick, start, cancel}) {
            button.setAlpha(button.isEnabled() ? 1f : 0.45f);
        }
        audioStatus.setText(audio.message);
        if (audio.phase == AudioJob.Phase.READY && audio.listener != null) {
            audio.phase = AudioJob.Phase.PICKING;
            try {
                startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE).setType(audio.output.mime)
                        .putExtra(Intent.EXTRA_TITLE, "converted." + audio.output.extension), CREATE);
            } catch (android.content.ActivityNotFoundException e) {
                audio.cancel();
                audioStatus.setText("没有可用的文件选择器");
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

    private void updateActions() {
        boolean enabled = !busy && editor.length() > 0;
        for (Button button : new Button[]{clear, copy, convert}) {
            button.setEnabled(enabled);
            button.setAlpha(enabled ? 1f : 0.45f);
        }
        status.setText(busy ? "正在转换…" : "将 CRLF 和 CR 统一为 LF");
    }

    private void convertText() {
        String text = editor.getText().toString();
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(editor.getWindowToken(), 0);
        busy = true;
        editor.setEnabled(false);
        updateActions();
        new Thread(() -> {
            try {
                String result = normalize(text);
                runOnUiThread(() -> finishConversion(result,
                        text.equals(result) ? "无需转换，未发现 CRLF 或 CR" : "已统一为 LF"));
            } catch (IOException e) {
                runOnUiThread(() -> finishConversion(null, "转换失败，原文已保留"));
            }
        }).start();
    }

    private void finishConversion(String result, String message) {
        if (isFinishing() || isDestroyed()) return;
        if (result != null) editor.setText(result);
        busy = false;
        editor.setEnabled(true);
        updateActions();
        status.setText(message);
    }

    private String normalize(String text) throws IOException {
        File temp = File.createTempFile("converting", ".txt", getCacheDir());
        try (RandomAccessFile file = new RandomAccessFile(temp, "rw")) {
            file.write(text.getBytes(StandardCharsets.UTF_8));
            int fd = ParcelFileDescriptor.dup(file.getFD()).detachFd();
            if (!normalizeLf(fd)) {
                throw new IOException("LF conversion failed");
            }
            file.seek(0);
            byte[] output = new byte[(int) file.length()];
            file.readFully(output);
            return new String(output, StandardCharsets.UTF_8);
        } finally {
            temp.delete();
        }
    }
}
