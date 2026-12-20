package org.converting;

import android.app.Activity;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.Toast;
import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("converting_android");
    }

    private static native boolean normalizeLf(int fd);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.setFitsSystemWindows(true);
        EditText editor = new EditText(this);
        editor.setId(android.R.id.edit);
        editor.setHint("输入或粘贴文本");
        Button convert = new Button(this);
        convert.setText("统一换行符为 LF");
        convert.setOnClickListener(view -> {
            String text = editor.getText().toString();
            convert.setEnabled(false);
            editor.setEnabled(false);
            new Thread(() -> {
                try {
                    String result = normalize(text);
                    runOnUiThread(() -> editor.setText(result));
                } catch (IOException e) {
                    runOnUiThread(() -> Toast.makeText(this, "转换失败", Toast.LENGTH_SHORT).show());
                } finally {
                    runOnUiThread(() -> {
                        editor.setEnabled(true);
                        convert.setEnabled(true);
                    });
                }
            }).start();
        });
        layout.addView(editor, new LinearLayout.LayoutParams(-1, 0, 1));
        layout.addView(convert);
        setContentView(layout);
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
