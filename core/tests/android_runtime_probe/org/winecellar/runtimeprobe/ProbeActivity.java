// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.runtimeprobe;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.os.Bundle;
import android.os.Build;
import android.graphics.Typeface;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.File;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.TimeUnit;

/** No permissions or user files. Executes only the bundled read-only diagnostic. */
public final class ProbeActivity extends Activity {
    private TextView output;
    private Button run;
    private static final int MAX = 16384;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        layout.setPadding(pad, pad, pad, pad);
        TextView title = new TextView(this);
        title.setText("Wine Cellar · Android runtime probe");
        title.setTextSize(22);
        layout.addView(title);
        TextView intro = new TextView(this);
        intro.setText("Native child process diagnostic only. No Wine, no root, no system changes.");
        layout.addView(intro);
        run = new Button(this);
        run.setText("Run native probe");
        run.setOnClickListener(v -> startProbe());
        layout.addView(run);
        Button copy = new Button(this);
        copy.setText("Copy results");
        copy.setOnClickListener(v -> {
            ClipboardManager clipboard = getSystemService(ClipboardManager.class);
            clipboard.setPrimaryClip(ClipData.newPlainText("Runtime probe", output.getText()));
        });
        layout.addView(copy);
        output = new TextView(this);
        output.setTextIsSelectable(true);
        output.setTypeface(Typeface.MONOSPACE);
        output.setText("Ready");
        ScrollView scroll = new ScrollView(this);
        scroll.addView(output);
        layout.addView(scroll, new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        setContentView(layout);
        startProbe();
    }

    private void startProbe() {
        run.setEnabled(false);
        output.setText("Running native probe…");
        new Thread(() -> {
            StringBuilder result = new StringBuilder();
            result.append("android_api=").append(Build.VERSION.SDK_INT)
                .append("\npackage_target=").append(getApplicationInfo().targetSdkVersion)
                .append("\n");
            Process child = null;
            try {
                File executable = new File(getApplicationInfo().nativeLibraryDir,
                    "libcellar_probe.so");
                result.append("packaged_executable=").append(executable.isFile()).append("\n");
                if (!executable.isFile()) throw new IllegalStateException("Bundled native probe missing");
                ProcessBuilder builder = new ProcessBuilder(executable.getAbsolutePath(),
                    "with spaces", "测试 🍷", "");
                builder.directory(getFilesDir());
                builder.environment().remove("LD_PRELOAD");
                builder.environment().remove("LD_LIBRARY_PATH");
                builder.environment().put("CELLAR_PROBE_VALUE", "native probe");
                builder.redirectErrorStream(true);
                child = builder.start();
                // Known bundled diagnostic writes <1 KiB; bound time and output.
                if (!child.waitFor(8, TimeUnit.SECONDS)) {
                    child.destroyForcibly();
                    throw new IllegalStateException("Native child timed out");
                }
                try (InputStream stream = child.getInputStream()) {
                    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
                    byte[] buffer = new byte[1024];
                    while (bytes.size() < MAX) {
                        int count = stream.read(buffer, 0, Math.min(buffer.length, MAX - bytes.size()));
                        if (count < 0) break;
                        bytes.write(buffer, 0, count);
                    }
                    result.append(new String(bytes.toByteArray(), StandardCharsets.UTF_8));
                }
                result.append("exit_code=").append(child.exitValue()).append("\n");
            } catch (Exception error) {
                result.append("launch_error=").append(error.getClass().getSimpleName())
                    .append(": ").append(error.getMessage()).append("\n");
            } finally {
                if (child != null && child.isAlive()) child.destroyForcibly();
            }
            final String text = result.toString();
            runOnUiThread(() -> {
                if (!isDestroyed()) {
                    output.setText(text);
                    run.setEnabled(true);
                }
            });
        }, "cellar-native-probe").start();
    }
}
