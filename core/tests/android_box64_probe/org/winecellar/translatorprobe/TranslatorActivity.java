// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.translatorprobe;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Bundle;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.TimeUnit;

/** Runs only the packaged translator and fixed, bundled x86-64 guests. */
public final class TranslatorActivity extends Activity {
    private TextView output;
    private Button run;
    private static final int MAX_LOG = 64 * 1024;
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        int pad = (int)(16 * getResources().getDisplayMetrics().density);
        layout.setPadding(pad, pad, pad, pad);
        TextView title = new TextView(this);
        title.setText("Wine Cellar · CPU probe");
        title.setTextSize(22);
        layout.addView(title);
        TextView intro = new TextView(this);
        intro.setText("Box64 0.4.6 + experimental glibc entry-point fix. No Wine, no root, no user file access.");
        layout.addView(intro);
        run = new Button(this);
        run.setText("Run translator tests");
        run.setOnClickListener(v -> startTests());
        layout.addView(run);
        Button copy = new Button(this);
        copy.setText("Copy results");
        copy.setOnClickListener(v ->
            getSystemService(ClipboardManager.class).setPrimaryClip(
                ClipData.newPlainText("CPU probe", output.getText())));
        layout.addView(copy);
        output = new TextView(this);
        output.setTextIsSelectable(true);
        output.setTypeface(Typeface.MONOSPACE);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(output);
        layout.addView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,0,1f));
        setContentView(layout);
        startTests();
    }

    private File guest(String asset, File work) throws Exception {
        File file = new File(work, asset);
        // Box64 checks the guest's Unix executable bit. These are x86-64 guest
        // data files passed to the packaged ARM64 translator, never exec'ed by Android.
        if (file.exists() && !file.delete()) throw new IllegalStateException("Cannot refresh guest");
        try (InputStream in = getAssets().open(asset); FileOutputStream out = new FileOutputStream(file)) {
            byte[] bytes = new byte[8192];
            for (int n; (n=in.read(bytes))!=-1;) out.write(bytes,0,n);
        }
        if (!file.setExecutable(true,true) || !file.setWritable(false,false))
            throw new IllegalStateException("Cannot set read-only guest permissions");
        return file;
    }

    private String runGuest(File translator, File work, File guest, boolean dynarec, String label) {
        StringBuilder text = new StringBuilder("\n== ").append(label)
            .append(" (dynarec=").append(dynarec ? 1 : 0).append(") ==\n");
        Process child = null;
        final ByteArrayOutputStream log = new ByteArrayOutputStream();
        Thread drain = null;
        try {
            ProcessBuilder pb = new ProcessBuilder(translator.getAbsolutePath(), guest.getAbsolutePath(),
                "with spaces", "测试 🍷", "");
            pb.directory(work);
            // Keep inherited system variables, explicitly remove loader overrides.
            pb.environment().remove("LD_PRELOAD");
            pb.environment().remove("LD_LIBRARY_PATH");
            pb.environment().put("HOME",work.getAbsolutePath());
            pb.environment().put("TMPDIR",work.getAbsolutePath());
            pb.environment().put("BOX64_DYNAREC",dynarec?"1":"0");
            pb.environment().put("BOX64_DYNACACHE","0");
            pb.environment().put("BOX64_LOG","1");
            pb.environment().put("BOX64_NOBANNER","0");
            pb.environment().put("CELLAR_TRANSLATOR_VALUE","x86 guest");
            pb.redirectErrorStream(true);
            child = pb.start();
            child.getOutputStream().close();
            final InputStream stream = child.getInputStream();
            drain = new Thread(() -> {
                try (InputStream in = stream) {
                    byte[] buffer = new byte[4096];
                    for(int n; (n=in.read(buffer))!=-1;) {
                        int keep = Math.min(n, MAX_LOG-log.size());
                        if (keep>0) log.write(buffer,0,keep);
                    }
                } catch(Exception ignored) { }
            },"box64-log");
            drain.start();
            boolean exited = child.waitFor(35,TimeUnit.SECONDS);
            if(!exited) {
                child.destroyForcibly();
                child.waitFor(3,TimeUnit.SECONDS);
                text.append("timeout=true\n");
            }
            drain.join(3000);
            if (drain.isAlive()) {
                stream.close();
                drain.join(1000);
            }
            String captured = new String(log.toByteArray(),StandardCharsets.UTF_8);
            text.append(captured);
            if (log.size()==MAX_LOG) text.append("\n[log truncated]\n");
            if(exited) text.append("exit_code=").append(child.exitValue()).append("\n");
            String marker = label.startsWith("syscall") ? "CELLAR_X86_64_SYSCALL=PASS" : "CELLAR_X86_64_GUEST=PASS";
            text.append("result=").append(exited && child.exitValue()==0 && captured.contains(marker) ? "PASS" : "FAIL").append("\n");
        } catch(Exception error) {
            text.append("launch_error=").append(error.getClass().getSimpleName())
                .append(": ").append(error.getMessage()).append("\n");
        } finally {
            if(child!=null && child.isAlive()) child.destroyForcibly();
        }
        return text.toString();
    }
    private void startTests() {
        run.setEnabled(false);
        output.setText("Running Box64 tests…");
        new Thread(() -> {
            StringBuilder result = new StringBuilder("android_api=").append(Build.VERSION.SDK_INT)
                .append("\npackage_target=").append(getApplicationInfo().targetSdkVersion).append("\n");
            try {
                File work = new File(getFilesDir(),"translator-probe");
                if (!work.isDirectory() && !work.mkdirs()) throw new IllegalStateException("Cannot create probe dir");
                File translator = new File(getApplicationInfo().nativeLibraryDir,"libcellar_box64.so");
                result.append("packaged_box64=").append(translator.isFile()).append("\n");
                if (!translator.isFile()) throw new IllegalStateException("Box64 executable missing");
                File sys = guest("guest_syscalls",work);
                File glibc = guest("guest_glibc",work);
                result.append(runGuest(translator,work,sys,true,"syscall"));
                result.append(runGuest(translator,work,glibc,false,"glibc interpreter"));
                result.append(runGuest(translator,work,glibc,true,"glibc dynarec"));
                File bionic = guest("guest_bionic",work);
                result.append(runGuest(translator,work,bionic,true,"bionic dynarec"));
            } catch(Exception error) {
                result.append("\nprobe_error=").append(error.getMessage()).append("\n");
            }
            String text = result.toString();
            runOnUiThread(() -> {if(!isDestroyed()){output.setText(text);run.setEnabled(true);}});
        },"cellar-translator-probe").start();
    }
}
