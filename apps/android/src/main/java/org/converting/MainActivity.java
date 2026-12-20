package org.converting;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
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
import android.widget.Button;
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
        layout.setBackgroundColor(page);
        configureWindow(layout, dark, page);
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
        setContentView(layout);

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
