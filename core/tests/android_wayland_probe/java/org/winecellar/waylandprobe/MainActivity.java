// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.waylandprobe;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.os.Bundle;
import android.graphics.Bitmap;
import android.view.PixelCopy;
import android.os.Handler;
import android.os.Looper;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.*;
import com.piperella.compositor.CompositorEngine;
import java.io.*;
import java.nio.charset.StandardCharsets;

/** No root, overlay, background service, notification or accessibility permissions. */
public final class MainActivity extends Activity implements SurfaceHolder.Callback {
    private final Handler main=new Handler(Looper.getMainLooper());
    private TextView status;
    private SurfaceView view;
    private StringBuilder transcript=new StringBuilder();
    private Process client;
    private int generation, sampleToken;
    private boolean surfaceAvailable, destroyed, firstFrame;
    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        LinearLayout root=new LinearLayout(this);root.setOrientation(LinearLayout.VERTICAL);
        TextView title=new TextView(this);title.setText("Wine Cellar · Wayland 首帧");title.setTextSize(22);root.addView(title);
        status=new TextView(this);status.setTextIsSelectable(true);status.setText("启动独立 compositor…");root.addView(status);
        LinearLayout controls=new LinearLayout(this);
        Button render=new Button(this);render.setText("再画一帧");render.setOnClickListener(v->requestFrame());controls.addView(render,new LinearLayout.LayoutParams(0,-2,1));
        Button restart=new Button(this);restart.setText("重启测试");restart.setOnClickListener(v->{stopAll();if(surfaceAvailable)start();});controls.addView(restart,new LinearLayout.LayoutParams(0,-2,1));
        Button copy=new Button(this);copy.setText("复制结果");copy.setOnClickListener(v->getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Wayland smoke",transcript.toString())));controls.addView(copy,new LinearLayout.LayoutParams(0,-2,1));root.addView(controls);
        view=new SurfaceView(this);view.getHolder().addCallback(this);root.addView(view,new LinearLayout.LayoutParams(-1,0,1));
        setContentView(root);
    }
    private void log(String line) {
        if(destroyed)return;
        transcript.append(line).append('\n');
        if(transcript.length()>8000)transcript.delete(0,transcript.length()-8000);
        String[] lines=transcript.toString().split("\n");
        StringBuilder tail=new StringBuilder();
        for(int i=Math.max(0,lines.length-7);i<lines.length;i++)tail.append(lines[i]).append('\n');
        status.setText(tail.toString());
    }
    @Override public void surfaceCreated(SurfaceHolder holder) {
        surfaceAvailable=true;
        if(CompositorEngine.running()){
            CompositorEngine.surfaceCreated(holder.getSurface());
            log("SURFACE_RECREATED");requestFrame();
        } else start();
    }
    @Override public void surfaceChanged(SurfaceHolder holder,int format,int w,int h) {
        if(CompositorEngine.running())CompositorEngine.surfaceChanged(w,h);
    }
    @Override public void surfaceDestroyed(SurfaceHolder holder) {
        surfaceAvailable=false;
        if(CompositorEngine.running()){CompositorEngine.surfaceDestroyed();log("SURFACE_DESTROYED");}
    }
    private void start() {
        if(destroyed||!surfaceAvailable||CompositorEngine.running())return;
        final int run=++generation;firstFrame=false;transcript.setLength(0);
        File data=getFilesDir();File socket=new File(data,"wl");
        if(!socket.isDirectory()&&!socket.mkdir()){log("FAIL socket directory");return;}
        int w=Math.max(320,view.getWidth()),h=Math.max(240,view.getHeight());
        try{
            int mhz=(int)(getDisplay().getRefreshRate()*1000);
            if(!CompositorEngine.start(view.getHolder().getSurface(),socket.getAbsolutePath(),data.getAbsolutePath(),w,h,mhz)){
                log("COMPOSITOR_START=FAIL");return;
            }
            log("COMPOSITOR_START=PASS "+w+"x"+h);
            File nativeDir=new File(getApplicationInfo().nativeLibraryDir);
            ProcessBuilder pb=new ProcessBuilder(new File(nativeDir,"libcellar_wl_probe.so").getAbsolutePath(),new File(socket,"wayland-0").getAbsolutePath());
            pb.directory(data).redirectErrorStream(true);
            pb.environment().remove("LD_PRELOAD");
            pb.environment().put("LD_LIBRARY_PATH",nativeDir.getAbsolutePath());
            final Process p=pb.start();client=p;log("CLIENT_PROCESS=STARTED");
            new Thread(()->{
                try (BufferedReader r=new BufferedReader(new InputStreamReader(p.getInputStream(),StandardCharsets.UTF_8))){
                    for(String line;(line=r.readLine())!=null;){
                        final String msg=line;
                        main.post(()->{if(run!=generation||destroyed)return;log(msg);if(msg.startsWith("WAYLAND_FRAME=PASS")){firstFrame=true;sampleFrame(run);}});
                    }
                    int code=p.waitFor();
                    main.post(()->{if(run==generation&&!destroyed)log("CLIENT_EXIT="+code);});
                }catch(Exception e){main.post(()->{if(run==generation&&!destroyed)log("CLIENT_ERROR="+e.getClass().getSimpleName());});}
            },"wayland-client-logs").start();
            main.postDelayed(()->{
                if(run==generation&&!destroyed&&!firstFrame){
                    log("FIRST_FRAME_TIMEOUT");p.destroyForcibly();
                }
            },15000);
        }catch(Exception|LinkageError e){log("FAIL "+e.getClass().getSimpleName()+": "+e.getMessage());stopAll();}
    }
    private void sampleFrame(int run) {
        final int token=++sampleToken;
        main.postDelayed(()->{
            if(run!=generation||token!=sampleToken||!surfaceAvailable||destroyed)return;
            Bitmap image=Bitmap.createBitmap(64,64,Bitmap.Config.ARGB_8888);
            try {
                PixelCopy.request(view,image,result->{
                    if(run!=generation||token!=sampleToken||!surfaceAvailable||destroyed){image.recycle();return;}
                    if(result!=PixelCopy.SUCCESS){log("PIXELCOPY_ERROR="+result);image.recycle();return;}
                    int colored=0,lit=0;
                    for(int y=0;y<64;y++)for(int x=0;x<64;x++){
                        int p=image.getPixel(x,y);
                        int r=(p>>16)&255,g=(p>>8)&255,b=p&255;
                        int max=Math.max(r,Math.max(g,b)),min=Math.min(r,Math.min(g,b));
                        if(max>60)lit++;
                        if(max>90&&max-min>45)colored++;
                    }
                    image.recycle();
                    log("PIXELCOPY_COLOR="+(colored>=16?"PASS":"MISSING")+" colored="+colored+" lit="+lit);
                },main);
            } catch (IllegalArgumentException e){image.recycle();log("PIXELCOPY_SURFACE_UNAVAILABLE");}
        },150);
    }
    private void requestFrame() {
        if(client==null||!client.isAlive()){log("CLIENT_NOT_RUNNING");return;}
        try{client.getOutputStream().write('R');client.getOutputStream().flush();log("FRAME_REQUEST");}
        catch(IOException e){log("FRAME_REQUEST_FAILED");}
    }
    private void stopAll() {
        generation++;
        Process p=client;client=null;
        if(p!=null){
            try{p.getOutputStream().close();}catch(IOException ignored){}
            p.destroy();
        }
        if(CompositorEngine.running())CompositorEngine.stop();
    }
    @Override protected void onDestroy(){destroyed=true;stopAll();super.onDestroy();}
}
