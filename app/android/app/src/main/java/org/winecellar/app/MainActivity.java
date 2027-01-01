// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import android.os.Handler;
import android.content.Intent;
import android.app.Activity;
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
    private native void nativeOpenWithRuntime(byte[] root, byte[] translator);
    private native byte[] nativeCall(byte[] request);

    static NativeCore instance() { return INSTANCE; }

    void call(File root, File nativeDir, String request, MethodChannel.Result result) {
        worker.execute(() -> {
            try {
                if (!loaded) {
                    System.loadLibrary("wine_cellar_core");
                    nativeOpenWithRuntime(root.getAbsolutePath().getBytes(StandardCharsets.UTF_8),
                        new File(nativeDir, "libcellar_box64.so").getAbsolutePath().getBytes(StandardCharsets.UTF_8));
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
    private static final int PICK_EXE=9041;
    private MethodChannel.Result pendingExe;
    private static final ExecutorService downloads=Executors.newSingleThreadExecutor();

    @Override
    public void configureFlutterEngine(FlutterEngine engine) {
        super.configureFlutterEngine(engine);
        File root = new File(getApplicationContext().getFilesDir(), "wine-cellar");
        File config = new File(getApplicationContext().getFilesDir(), "wine-cellar-ui");
        File nativeDir=new File(getApplicationInfo().nativeLibraryDir);
        channel = new MethodChannel(engine.getDartExecutor().getBinaryMessenger(),
            "org.winecellar.app/core");
        channel.setMethodCallHandler((call, result) -> {
            switch (call.method) {
                case "configDirectory":
                    result.success(config.getAbsolutePath());
                    break;
                case "waylandProbeAvailable":
                    result.success(WaylandDisplayActivity.packaged());
                    break;
                case "openWaylandProbe":
                    if(!WaylandDisplayActivity.packaged()){result.error("display_provider_unavailable","Optional standalone Wayland provider not packaged",null);break;}
                    startActivity(new Intent(this,WaylandDisplayActivity.class));
                    result.success(null);
                    break;
                case "selectWindowsExecutable":
                    if (pendingExe != null) { result.error("busy","File picker already open",null); break; }
                    pendingExe=result;
                    Intent picker=new Intent(Intent.ACTION_OPEN_DOCUMENT);
                    picker.setType("*/*");picker.addCategory(Intent.CATEGORY_OPENABLE);
                    try { startActivityForResult(picker,PICK_EXE); }
                    catch(Exception e){pendingExe=null;result.error("file_picker",e.getMessage(),null);}
                    break;
                case "androidRunnerCatalog":
                    downloads.execute(() -> {
                        try {
                            var entries=PinnedRuntimeDownload.catalog(root.toPath(),new File(nativeDir,"libcellar_box64.so").isFile());
                            new Handler(Looper.getMainLooper()).post(()->result.success(entries));
                        } catch(Exception e) {
                            new Handler(Looper.getMainLooper()).post(()->result.error("runner_catalog",e.getMessage(),null));
                        }
                    });
                    break;
                case "downloadAndroidRunner":
                    if (!(call.arguments instanceof String)) {result.error("invalid_request","Expected a catalog runner ID",null);break;}
                    final String runnerId=(String)call.arguments;
                    downloads.execute(() -> {
                        try {
                            String path=PinnedRuntimeDownload.download(root.toPath(),runnerId).toString();
                            new Handler(Looper.getMainLooper()).post(()->result.success(path));
                        } catch(Exception e) {
                            new Handler(Looper.getMainLooper()).post(()->result.error("runner_download",e.getMessage(),null));
                        }
                    });
                    break;
                case "call":
                    if (call.arguments instanceof String) {
                        NativeCore.instance().call(root, nativeDir, (String) call.arguments, result);
                    } else {
                        result.error("invalid_request", "Expected a JSON string", null);
                    }
                    break;
                default:
                    result.notImplemented();
            }
        });
    }

    @Override public void onActivityResult(int requestCode,int resultCode,Intent data) {
        super.onActivityResult(requestCode,resultCode,data);
        if(requestCode!=PICK_EXE||pendingExe==null)return;
        MethodChannel.Result result=pendingExe;pendingExe=null;
        if(resultCode!=Activity.RESULT_OK||data==null||data.getData()==null){result.success(null);return;}
        var uri=data.getData();var context=getApplicationContext();
        downloads.execute(()->{
            try{String path=ExecutableImport.importExe(context.getContentResolver(),uri,new File(context.getFilesDir(),"wine-cellar").toPath()).toString();
                new Handler(Looper.getMainLooper()).post(()->result.success(path));}
            catch(Exception e){new Handler(Looper.getMainLooper()).post(()->result.error("exe_import",e.getMessage(),null));}
        });
    }

    @Override
    public void cleanUpFlutterEngine(FlutterEngine engine) {
        if (pendingExe != null) {pendingExe.success(null);pendingExe=null;}
        if (channel != null) {
            channel.setMethodCallHandler(null);
            channel = null;
        }
        super.cleanUpFlutterEngine(engine);
    }
}
