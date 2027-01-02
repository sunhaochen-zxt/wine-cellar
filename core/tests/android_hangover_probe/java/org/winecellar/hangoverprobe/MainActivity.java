// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
import android.app.Activity;
import android.content.*;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.*;
import android.widget.*;
import com.piperella.compositor.CompositorEngine;
import java.io.*;
import java.nio.file.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.TimeUnit;

public final class MainActivity extends Activity implements SurfaceHolder.Callback {
    private final Handler main=new Handler(Looper.getMainLooper());
    private TextView status;
    private GuestInputView view;
    private Button start;
    private final StringBuilder transcript=new StringBuilder();
    private volatile Process wineProcess;
    private volatile boolean destroyed, canceled;
    private boolean surfaceAvailable,busy;
    @Override public void onCreate(Bundle saved){
        super.onCreate(saved);
        LinearLayout root=new LinearLayout(this);root.setOrientation(LinearLayout.VERTICAL);
        TextView title=new TextView(this);title.setText("Wine Cellar · Wayland Input V5");title.setTextSize(22);root.addView(title);
        status=new TextView(this);status.setTextIsSelectable(true);status.setMaxLines(5);status.setMinLines(5);status.setText("先运行原生版本检查，再下载官方 Bionic 包约 340 MB。");root.addView(status);
        LinearLayout controls=new LinearLayout(this);
        start=new Button(this);start.setText("下载并启动");start.setOnClickListener(v->launch());controls.addView(start,new LinearLayout.LayoutParams(0,-2,1));
        Button copy=new Button(this);copy.setText("复制结果");copy.setOnClickListener(v->getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Wine Wayland",transcript.toString())));controls.addView(copy,new LinearLayout.LayoutParams(0,-2,1));
        Button sample=new Button(this);sample.setText("测画面");sample.setOnClickListener(v->sample());controls.addView(sample,new LinearLayout.LayoutParams(0,-2,1));
        Button keyboard=new Button(this);keyboard.setText("键盘");keyboard.setOnClickListener(v->view.showKeyboard());controls.addView(keyboard,new LinearLayout.LayoutParams(0,-2,1));
        root.addView(controls);
        view=new GuestInputView(this);view.getHolder().addCallback(this);root.addView(view,new LinearLayout.LayoutParams(-1,0,1));setContentView(root);
    }
    private void log(String line){
        if(destroyed)return;
        transcript.append(line).append('\n');if(transcript.length()>24000)transcript.delete(0,transcript.length()-24000);
        String[] lines=transcript.toString().split("\n");StringBuilder tail=new StringBuilder();
        for(int i=Math.max(0,lines.length-8);i<lines.length;i++)tail.append(lines[i]).append('\n');
        status.setText(tail.toString());
    }
    private void post(String line){main.post(()->log(line));}
    private File socket(){return new File(getFilesDir(),"wl");}
    @Override public void surfaceCreated(SurfaceHolder h){
        surfaceAvailable=true;
        if(CompositorEngine.running()){CompositorEngine.surfaceCreated(h.getSurface());log("SURFACE_RECREATED");}
        else{
            try{
                File dir=socket();if(!dir.isDirectory()&&!dir.mkdir())throw new IOException("socket dir");
                int w=Math.max(320,view.getWidth()),height=Math.max(240,view.getHeight());
                log("COMPOSITOR_START="+(CompositorEngine.start(h.getSurface(),dir.getAbsolutePath(),getFilesDir().getAbsolutePath(),w,height,(int)(getDisplay().getRefreshRate()*1000))?"PASS":"FAIL"));
            }catch(Exception|LinkageError e){log("COMPOSITOR_FAIL="+e);}
        }
    }
    @Override public void surfaceChanged(SurfaceHolder h,int f,int w,int height){view.renderSize(w,height);if(CompositorEngine.running())CompositorEngine.surfaceChanged(w,height);}
    @Override public void surfaceDestroyed(SurfaceHolder h){view.release();surfaceAvailable=false;if(CompositorEngine.running()){CompositorEngine.surfaceDestroyed();log("SURFACE_DESTROYED");}}
    private Map<String,String> environment(File root,File prefix)throws IOException{
        File usr=new File(root,"usr"),wine=new File(usr,"opt/hangover-wine"),tmp=new File(getFilesDir(),"wine-tmp");
        Files.createDirectories(tmp.toPath().resolve("font-cache"));
        File font=new File(getFilesDir(),"fonts.conf");
        Files.write(font.toPath(),("<?xml version=\"1.0\"?><!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\"><fontconfig><dir>/system/fonts</dir><cachedir>"+tmp.getAbsolutePath()+"/font-cache</cachedir></fontconfig>").getBytes(StandardCharsets.UTF_8));
        File nativeDir=new File(getApplicationInfo().nativeLibraryDir).getCanonicalFile();
        Map<String,String> env=new HashMap<>();
        env.put("HOME",getFilesDir().getAbsolutePath());env.put("TMPDIR",tmp.getAbsolutePath());
        env.put("XDG_RUNTIME_DIR",socket().getAbsolutePath());env.put("WAYLAND_DISPLAY","wayland-0");
        env.put("WINEPREFIX",prefix.getAbsolutePath());env.put("WINEARCH","win64");
        env.put("PREFIX",usr.getAbsolutePath());env.put("TERMUX_PREFIX",usr.getAbsolutePath());
        env.put("WINELOADER",new File(wine,"bin/wine").getAbsolutePath());
        env.put("WINESERVER",new File(wine,"bin/wineserver").getAbsolutePath());
        env.put("WINEDLLPATH",new File(wine,"lib/wine").getAbsolutePath());
        env.put("WINEDATADIR",new File(wine,"share/wine").getAbsolutePath());
        env.put("WINEDEBUG","fixme-all,warn-all,err+all");env.put("WINEDLLOVERRIDES","mscoree,mshtml=;winemenubuilder.exe=d");
        env.put("WINEESYNC","0");env.put("WINEFSYNC","0");env.put("PROTON_NO_NTSYNC","1");
        env.put("WINE_WAYLAND_PREFER_SYSTEM_MEMORY_BACKED_BUFFERS","1");
        env.put("PIPERELLA_VULKAN_LIB","libvulkan.so");
        env.put("PATH",new File(wine,"bin").getAbsolutePath()+":/system/bin");
        env.put("LD_LIBRARY_PATH",new File(wine,"lib/wine/aarch64-unix")+":"+new File(usr,"lib"));
        env.put("LD_PRELOAD",new File(nativeDir,"libcellar_ho_relocate.so").getAbsolutePath());
        env.put("CELLAR_NATIVE_DIR",nativeDir.getAbsolutePath());env.put("CELLAR_RUNTIME_ROOT",root.getAbsolutePath());
        env.put("FONTCONFIG_PATH",getFilesDir().getAbsolutePath());env.put("FONTCONFIG_FILE",font.getAbsolutePath());
        env.put("XKB_CONFIG_ROOT",new File(usr,"share/xkeyboard-config-2").getAbsolutePath());env.put("LC_ALL","C.UTF-8");
        return env;
    }
    private Process run(File root,File prefix,String binary,String...args)throws IOException{
        ArrayList<String> cmd=new ArrayList<>();
        cmd.add(new File(root,"usr/opt/hangover-wine/bin/"+binary).getAbsolutePath());
        Collections.addAll(cmd,args);
        ProcessBuilder p=new ProcessBuilder(cmd).directory(getFilesDir()).redirectErrorStream(true);
        p.environment().remove("LD_PRELOAD");p.environment().remove("LD_LIBRARY_PATH");p.environment().remove("DISPLAY");p.environment().remove("WINELOADERNOEXEC");
        p.environment().putAll(environment(root,prefix));return p.start();
    }
    private int stage(File root,File prefix,String label,String binary,int timeout,String...args)throws Exception{
        if(canceled)throw new IOException("Canceled");
        post("RUN="+label);
        Process p=run(root,prefix,binary,args);wineProcess=p;
        Thread t=new Thread(()->{try(BufferedReader r=new BufferedReader(new InputStreamReader(p.getInputStream(),StandardCharsets.UTF_8))){
            String line;while((line=r.readLine())!=null)post("["+label+"] "+line);
        }catch(IOException ignored){}},"hangover-output");t.start();
        boolean exited=p.waitFor(timeout,TimeUnit.SECONDS);
        if(!exited){p.destroyForcibly();p.waitFor(3,TimeUnit.SECONDS);}
        t.join(1000);wineProcess=null;
        int code=exited?p.exitValue():-1;post(label+"_EXIT="+code);
        return code;
    }
    private void launch(){
        if(busy||destroyed||!CompositorEngine.running())return;
        busy=true;start.setEnabled(false);canceled=false;transcript.setLength(0);
        new Thread(()->{
            try{
                File preflight=new File(getFilesDir(),"ho-native-check");HangoverInstall.links(this,preflight);
                HangoverInstall.preflightNls(this,preflight);post("PREFLIGHT_NLS=PASS");
                File versionPrefix=new File(getFilesDir(),"ho-version-prefix");
                File newPrefix=new File(getFilesDir(),"wineprefix-v3");
                if(stage(preflight,versionPrefix,"WINE_VERSION","wine",30,"--version")!=0||
                   stage(preflight,versionPrefix,"WINESERVER_VERSION","wineserver",30,"--version")!=0)
                    throw new IOException("Native launcher preflight failed; no archive downloaded");
                File root=HangoverInstall.prepare(this,this::post);
                if(canceled)return;
                File initialized=new File(newPrefix,".cellar-initialized");
                if(!newPrefix.exists()){post("PREFIX_SEED=START");post(HangoverInstall.nativeSeedPrefix(root.getAbsolutePath(),newPrefix.getAbsolutePath()));}
                // Wine can return success while a live wineserver still has
                // registry writes buffered. Verify the live registry, not a
                // racy existence check immediately after wineboot.
                boolean ready=PrefixReadiness.persisted(newPrefix);
                if(ready)ready=stage(root,newPrefix,"PREFIX_REUSE","wine",45,"reg","query","HKLM\\Software\\Microsoft\\Windows NT\\CurrentVersion")==0;
                if(!ready){
                    if(stage(root,newPrefix,"WINEBOOT","wine",240,"wineboot","--init")!=0)
                        throw new IOException("Wineboot returned failure");
                    if(stage(root,newPrefix,"PREFIX_REGISTRY","wine",60,"reg","query","HKLM\\Software\\Microsoft\\Windows NT\\CurrentVersion")!=0)
                        throw new IOException("Wine registry could not be opened after wineboot");
                }
                post("PREFIX_REGISTRY=PASS");
                if(stage(root,newPrefix,"WAYLAND_REG","wine",45,"reg","add","HKCU\\Software\\Wine\\Drivers","/v","Graphics","/d","wayland","/f")!=0)
                    throw new IOException("Wayland driver registry setup failed");
                if(PrefixReadiness.persisted(newPrefix)){
                    Files.write(initialized.toPath(),new byte[]{1});
                    post("PREFIX_PERSISTED=PASS");
                }else{
                    post("PREFIX_PERSISTED=PENDING (live registry verified)");
                }
                post("NOTEPAD=LAUNCH");
                main.postDelayed(this::sample,5000);
                stage(root,newPrefix,"NOTEPAD","wine",1800,"notepad");
            }catch(Exception|LinkageError e){post("FAIL="+e);}
            finally{main.post(()->{busy=false;if(!destroyed)start.setEnabled(true);});}
        },"hangover-runner").start();
    }
    private void sample(){
        if(!surfaceAvailable||destroyed)return;
        Bitmap b=Bitmap.createBitmap(64,64,Bitmap.Config.ARGB_8888);
        try{PixelCopy.request(view,b,result->{
            if(result!=PixelCopy.SUCCESS)log("PIXELCOPY_ERROR="+result);
            else{
                int lit=0;for(int y=0;y<64;y++)for(int x=0;x<64;x++){int p=b.getPixel(x,y);if(((p>>16)&255)>60||((p>>8)&255)>60||(p&255)>60)lit++;}
                log("PIXELCOPY_LIT="+lit);
                if(CompositorEngine.running())log("WINDOWS="+CompositorEngine.windows());
            }b.recycle();
        },main);}catch(IllegalArgumentException e){b.recycle();log("PIXELCOPY_SURFACE_UNAVAILABLE");}
    }
    @Override public void onWindowFocusChanged(boolean focused){if(!focused&&view!=null)view.release();super.onWindowFocusChanged(focused);}
    @Override protected void onDestroy(){destroyed=true;canceled=true;Process p=wineProcess;if(p!=null)p.destroy();if(CompositorEngine.running())CompositorEngine.stop();super.onDestroy();}
}
