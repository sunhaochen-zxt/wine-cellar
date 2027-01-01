// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import android.os.Handler;
import android.os.Looper;
import io.flutter.embedding.android.FlutterActivity;
import io.flutter.embedding.engine.FlutterEngine;
import io.flutter.plugin.common.MethodChannel;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Application-process bridge. Native requests never block Flutter's UI thread. */
final class NativeCore {
    private static final NativeCore INSTANCE = new NativeCore();
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    private boolean loaded;
    private native void nativeOpen(byte[] root);
    private native byte[] nativeCall(byte[] request);

    static NativeCore instance() { return INSTANCE; }

    void call(File root, String request, MethodChannel.Result result) {
        worker.execute(() -> {
            try {
                if (!loaded) {
                    System.loadLibrary("wine_cellar_core");
                    nativeOpen(root.getAbsolutePath().getBytes(StandardCharsets.UTF_8));
                    loaded = true;
                }
                String response = new String(nativeCall(request.getBytes(StandardCharsets.UTF_8)),
                    StandardCharsets.UTF_8);
                main.post(() -> result.success(response));
            } catch (Exception | LinkageError error) {
                String message = error.getMessage() == null ? "Native core failed" : error.getMessage();
                main.post(() -> result.error("native_core", message, null));
            }
        });
    }
}

public final class MainActivity extends FlutterActivity {
    private MethodChannel channel;

    @Override
    public void configureFlutterEngine(FlutterEngine engine) {
        super.configureFlutterEngine(engine);
        File root = new File(getApplicationContext().getFilesDir(), "wine-cellar");
        File config = new File(getApplicationContext().getFilesDir(), "wine-cellar-ui");
        channel = new MethodChannel(engine.getDartExecutor().getBinaryMessenger(),
            "org.winecellar.app/core");
        channel.setMethodCallHandler((call, result) -> {
            switch (call.method) {
                case "configDirectory":
                    result.success(config.getAbsolutePath());
                    break;
                case "call":
                    if (call.arguments instanceof String) {
                        NativeCore.instance().call(root, (String) call.arguments, result);
                    } else {
                        result.error("invalid_request", "Expected a JSON string", null);
                    }
                    break;
                default:
                    result.notImplemented();
            }
        });
    }

    @Override
    public void cleanUpFlutterEngine(FlutterEngine engine) {
        if (channel != null) {
            channel.setMethodCallHandler(null);
            channel = null;
        }
        super.cleanUpFlutterEngine(engine);
    }
}
