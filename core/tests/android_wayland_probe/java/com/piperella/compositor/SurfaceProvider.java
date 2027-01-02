// SPDX-License-Identifier: GPL-3.0-only
package com.piperella.compositor;

/** Exact input JNI entry points implemented by the pinned Piperella compositor. */
final class SurfaceProvider {
    static native void nativeDispatchMotion(long h,int source,int action,int id,float x,float y,int buttons,long ns);
    static native void nativeDispatchKey(long h,int scanCode,int action,long ns);
    static native void nativeDispatchScroll(long h,float dx,float dy,long ns);
}
