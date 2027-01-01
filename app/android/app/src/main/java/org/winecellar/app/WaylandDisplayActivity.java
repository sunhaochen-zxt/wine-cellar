// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import android.app.Activity;
import android.os.Build;
import android.os.Bundle;
import android.widget.TextView;

/**
 * Standalone display-provider smoke entry point, independent of Flutter and Wine.
 * Optional Piperella AAR is supplied by an explicit development build.
 * It does not advertise a connected Wine display or start Wine processes.
 */
public final class WaylandDisplayActivity extends Activity {
    private Object engine;
    static boolean packaged() {
        if (Build.VERSION.SDK_INT < 36) return false;
        try {
            Class.forName("com.piperella.compositor.CompositorEngine", false,
                WaylandDisplayActivity.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException | LinkageError error) { return false; }
    }
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        TextView status = new TextView(this);
        status.setPadding(20,20,20,20);
        status.setText("Experimental standalone Wayland surface. No Wine client connected.");
        setContentView(status);
        if (!packaged()) { status.setText("Wayland provider is not packaged or Android 16+ is required."); return; }
        try {
            Class<?> type=Class.forName("com.piperella.compositor.CompositorEngine");
            engine=type.getConstructor(Activity.class).newInstance(this);
            type.getMethod("start",int.class,int.class).invoke(engine,1280,720);
        } catch (ReflectiveOperationException | LinkageError error) {
            engine=null;
            status.setText("Wayland compositor startup failed: "+error.getClass().getSimpleName());
        }
    }
    @Override public void onDestroy() {
        if (isFinishing() && engine!=null) {
            try { engine.getClass().getMethod("stop").invoke(engine); }
            catch (ReflectiveOperationException | LinkageError ignored) {}
        }
        engine=null;
        super.onDestroy();
    }
}
