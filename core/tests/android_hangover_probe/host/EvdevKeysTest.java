// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
import android.view.KeyEvent;
public class EvdevKeysTest {
    public static void main(String[] args) {
        int checks=0;
        int[] letters={30,48,46,32,18,33,34,35,23,36,37,38,50,49,24,25,16,19,31,20,22,47,17,45,21,44};
        for(int i=0;i<26;i++){if(EvdevKeys.lookup(KeyEvent.KEYCODE_A+i)!=letters[i])throw new AssertionError("letter "+i);checks++;}
        for(int i=0;i<9;i++){if(EvdevKeys.lookup(KeyEvent.KEYCODE_1+i)!=2+i)throw new AssertionError("number "+i);checks++;}
        int[][] pairs={{KeyEvent.KEYCODE_0,11},{KeyEvent.KEYCODE_SHIFT_LEFT,42},{KeyEvent.KEYCODE_CTRL_RIGHT,97},{KeyEvent.KEYCODE_ENTER,28},{KeyEvent.KEYCODE_DEL,14},{KeyEvent.KEYCODE_DPAD_LEFT,105},{KeyEvent.KEYCODE_F12,88},{KeyEvent.KEYCODE_BACK,0},{KeyEvent.KEYCODE_VOLUME_UP,0}};
        for(int[] p:pairs){if(EvdevKeys.lookup(p[0])!=p[1])throw new AssertionError("key "+p[0]);checks++;}
        System.out.println("EVDEV_MAPPING=PASS checks="+checks);
    }
}
