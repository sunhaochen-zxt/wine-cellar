// SPDX-License-Identifier: GPL-3.0-only
package com.piperella.compositor;

import android.os.Handler;
import android.os.Looper;
import android.view.Choreographer;
import android.view.Surface;

/** Thin display/input JNI host for the pinned Piperella native implementation. */
public final class CompositorEngine {
    static { System.loadLibrary("piperella_compositor"); }
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static long handle;
    private static boolean surfaceReady, framePosted;
    private static final Choreographer.FrameCallback frame = new Choreographer.FrameCallback() {
        @Override public void doFrame(long t) {
            framePosted = false;
            if (handle != 0 && surfaceReady && nativeOnVsync(handle,t)) arm();
        }
    };
    private static void arm() {
        if(handle==0 || !surfaceReady || framePosted) return;
        framePosted=true;
        Choreographer.getInstance().postFrameCallback(frame);
    }
    // This exact callback is invoked from Piperella's native dispatch thread.
    public static void startVsync() { main.post(CompositorEngine::arm); }
    public static boolean start(Surface s,String socketDir,String dataDir,int w,int h,int mhz) {
        if(handle!=0) return false;
        handle=nativeStart(s,socketDir,dataDir,w,h,mhz);
        surfaceReady=handle!=0;
        arm();
        return surfaceReady;
    }
    public static boolean running() { return handle!=0; }
    public static void surfaceCreated(Surface s) {
        if(handle!=0){ nativeOnSurfaceCreated(handle,s);surfaceReady=true;arm(); }
    }
    public static void surfaceChanged(int w,int h) {
        if(handle!=0 && w>0 && h>0){nativeOnSurfaceChanged(handle,w,h);arm();}
    }
    public static void surfaceDestroyed() {
        surfaceReady=false; framePosted=false;
        Choreographer.getInstance().removeFrameCallback(frame);
        if(handle!=0) nativeOnSurfaceDestroyed(handle);
    }
    public static void stop() {
        surfaceReady=false; framePosted=false;
        Choreographer.getInstance().removeFrameCallback(frame);
        long old=handle;handle=0;
        if(old!=0)nativeStop(old);
    }
    public static void pointer(int action,float x,float y,int buttons,long ns) {
        if(handle!=0 && surfaceReady) SurfaceProvider.nativeDispatchMotion(handle,0x2002,action,0,x,y,buttons,ns);
    }
    public static void key(int evdev,boolean down,long ns) {
        if(handle!=0) SurfaceProvider.nativeDispatchKey(handle,evdev,down?0:1,ns);
    }
    public static void scroll(float dx,float dy,long ns) {
        if(handle!=0 && surfaceReady) SurfaceProvider.nativeDispatchScroll(handle,dx,dy,ns);
    }
    public static long imeEpoch() {
        return handle==0||!surfaceReady?0:nativeImeEpoch(handle);
    }
    public static int commitUtf8(byte[] text,long expected) {
        return handle==0||!surfaceReady?(expected!=0?-1:0):nativeCommitUtf8(handle,text,expected);
    }
    private static native long nativeImeEpoch(long h);
    private static native int nativeCommitUtf8(long h,byte[] text,long expected);
    public static String windows() { return handle==0?"[]":nativeGetWindowList(handle); }
    private static native long nativeStart(Surface s,String socketDir,String dataDir,int w,int h,int refreshMhz);
    private static native void nativeStop(long h);
    private static native boolean nativeOnVsync(long h,long time);
    private static native void nativeOnSurfaceCreated(long h,Surface s);
    private static native void nativeOnSurfaceChanged(long h,int w,int height);
    private static native void nativeOnSurfaceDestroyed(long h);
    private static native String nativeGetWindowList(long h);
}
