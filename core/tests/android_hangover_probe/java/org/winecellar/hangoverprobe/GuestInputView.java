// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.view.*;
import android.view.inputmethod.*;
import com.piperella.compositor.CompositorEngine;
import java.nio.charset.StandardCharsets;
import android.text.InputType;
import java.util.HashSet;
import java.util.Set;

/**
 * Android view -> Piperella wl_pointer/wl_keyboard.
 * Uses its existing evdev and mouse button ABI (not a second Wayland server).
 * Absolute touch gestures follow Piperella's Android Notepad++ example.
 * Final IME text uses Wayland text-input-v3; hardware keys and ASCII fallback
 * use the evdev seat. Interim Pinyin is never forwarded as committed text.
 */
final class GuestInputView extends SurfaceView {
    private final Handler main=new Handler(Looper.getMainLooper());
    private final KeyCharacterMap charMap=KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);
    private final Set<Integer> held=new HashSet<>();
    private final int slop;
    private int width,height, finger=-1, buttons;
    private float downX,downY,lastX,lastY;
    private boolean dragging,longClicked,multi;
    private ImeComposition composition;
    private final Runnable longPress=()->{
        if(finger>=0&&!dragging&&!multi){
            longClicked=true;mouse(2,downX,downY,MotionEvent.BUTTON_SECONDARY);
            mouse(2,downX,downY,0);
        }
    };
    GuestInputView(Context c){
        super(c);setFocusable(true);setFocusableInTouchMode(true);setClickable(true);
        slop=ViewConfiguration.get(c).getScaledTouchSlop();
    }
    void renderSize(int w,int h){width=w;height=h;}
    private void mouse(int action,float x,float y,int state){
        lastX=x;lastY=y;buttons=state;
        float sx=Math.max(0,Math.min(Math.max(0,width-1),x*width/Math.max(1,getWidth())));
        float sy=Math.max(0,Math.min(Math.max(0,height-1),y*height/Math.max(1,getHeight())));
        if(width>0&&height>0)CompositorEngine.pointer(action,sx,sy,state,System.nanoTime());
    }
    void release(){
        main.removeCallbacks(longPress);
        if(composition!=null)composition.cancel();
        if(buttons!=0)mouse(2,lastX,lastY,0);
        for(int code:held)CompositorEngine.key(code,false,System.nanoTime());
        held.clear();finger=-1;dragging=false;longClicked=false;multi=false;
    }
    @Override public boolean onTouchEvent(MotionEvent e){
        if(!CompositorEngine.running())return false;
        int action=e.getActionMasked();
        if(e.isFromSource(InputDevice.SOURCE_MOUSE)){
            if(action==MotionEvent.ACTION_DOWN)requestFocus();
            mouse(2,e.getX(),e.getY(),action==MotionEvent.ACTION_CANCEL?0:e.getButtonState());
            return true;
        }
        switch(action){
            case MotionEvent.ACTION_DOWN:
                if(composition!=null)composition.cancel();
                requestFocus();finger=e.getPointerId(0);downX=e.getX();downY=e.getY();
                dragging=false;longClicked=false;multi=false;
                mouse(2,downX,downY,0);main.postDelayed(longPress,ViewConfiguration.getLongPressTimeout());
                return true;
            case MotionEvent.ACTION_POINTER_DOWN:
                multi=true;main.removeCallbacks(longPress);
                if(buttons!=0)mouse(2,lastX,lastY,0);
                return true;
            case MotionEvent.ACTION_MOVE:
                int i=e.findPointerIndex(finger);
                if(i<0||multi||longClicked)return true;
                float x=e.getX(i),y=e.getY(i);
                if(!dragging&&Math.hypot(x-downX,y-downY)>slop){
                    dragging=true;main.removeCallbacks(longPress);
                    mouse(2,downX,downY,MotionEvent.BUTTON_PRIMARY);
                }
                mouse(2,x,y,dragging?MotionEvent.BUTTON_PRIMARY:0);
                return true;
            case MotionEvent.ACTION_POINTER_UP:
                if(e.getPointerId(e.getActionIndex())==finger){finger=-1;main.removeCallbacks(longPress);}
                return true;
            case MotionEvent.ACTION_UP:
                main.removeCallbacks(longPress);
                if(!multi&&!longClicked&&finger>=0){
                    if(!dragging)mouse(2,e.getX(),e.getY(),MotionEvent.BUTTON_PRIMARY);
                    mouse(2,e.getX(),e.getY(),0);
                }else if(buttons!=0)mouse(2,lastX,lastY,0);
                finger=-1;dragging=false;longClicked=false;multi=false;performClick();return true;
            case MotionEvent.ACTION_CANCEL:
                release();return true;
            default:return true;
        }
    }
    @Override public boolean performClick(){super.performClick();return true;}
    @Override public boolean onGenericMotionEvent(MotionEvent e){
        if(!e.isFromSource(InputDevice.SOURCE_MOUSE))return super.onGenericMotionEvent(e);
        switch(e.getActionMasked()){
            case MotionEvent.ACTION_HOVER_MOVE: case MotionEvent.ACTION_HOVER_ENTER: case MotionEvent.ACTION_HOVER_EXIT:
                mouse(e.getActionMasked(),e.getX(),e.getY(),e.getButtonState());return true;
            case MotionEvent.ACTION_BUTTON_PRESS: case MotionEvent.ACTION_BUTTON_RELEASE:
                requestFocus();mouse(2,e.getX(),e.getY(),e.getButtonState());return true;
            case MotionEvent.ACTION_SCROLL:
                mouse(2,e.getX(),e.getY(),e.getButtonState());
                CompositorEngine.scroll(e.getAxisValue(MotionEvent.AXIS_HSCROLL),-e.getAxisValue(MotionEvent.AXIS_VSCROLL),System.nanoTime());return true;
            default:return super.onGenericMotionEvent(e);
        }
    }
    private void key(int code,boolean down){
        if(code<=0||!CompositorEngine.running())return;
        if(down?held.add(code):held.remove(code))CompositorEngine.key(code,down,System.nanoTime());
    }
    private boolean forward(KeyEvent e){
        if(e.getAction()==KeyEvent.ACTION_MULTIPLE){
            return e.getCharacters()!=null&&characters(e.getCharacters());
        }
        int code=EvdevKeys.lookup(e.getKeyCode());
        if(code==0)return false;
        if(e.getAction()!=KeyEvent.ACTION_DOWN&&e.getAction()!=KeyEvent.ACTION_UP)return false;
        key(code,e.getAction()==KeyEvent.ACTION_DOWN);
        return true;
    }
    @Override public boolean onKeyDown(int k,KeyEvent e){return forward(e)||super.onKeyDown(k,e);}
    @Override public boolean onKeyUp(int k,KeyEvent e){return forward(e)||super.onKeyUp(k,e);}
    @Override public boolean onKeyMultiple(int k,int repeats,KeyEvent e){return forward(e)||super.onKeyMultiple(k,repeats,e);}
    private boolean characters(CharSequence text){
        if(text==null||text.length()==0)return true;
        KeyEvent[] events=charMap.getEvents(text.toString().toCharArray());
        if(events==null){android.widget.Toast.makeText(getContext(),"当前窗口未启用文本输入",android.widget.Toast.LENGTH_SHORT).show();return false;}
        for(KeyEvent e:events)forward(e);
        return true;
    }
    private void tap(int code){key(code,true);key(code,false);}
    @Override public boolean onCheckIsTextEditor(){return true;}
    private boolean commitCharacters(CharSequence value,long epoch){
        if(value==null||value.length()==0)return true;
        String text=value.toString();
        if(text.indexOf(0)>=0||!StandardCharsets.UTF_8.newEncoder().canEncode(text))return false;
        byte[] utf8=text.getBytes(StandardCharsets.UTF_8);
        if(utf8.length>4000)return false;
        int result=CompositorEngine.commitUtf8(utf8,epoch);
        if(result>0)return true;
        if(result<0||epoch!=0)return false; // never retry stale text into another window
        return characters(text);
    }
    @Override public InputConnection onCreateInputConnection(EditorInfo out){
        // A text editor allows Android IMEs to offer candidate composition.
        // No surrounding guest text is exposed; raw control keys remain evdev.
        out.inputType=InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE;
        out.imeOptions=EditorInfo.IME_FLAG_NO_FULLSCREEN|EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        final ImeComposition local=new ImeComposition();
        composition=local;
        return new BaseInputConnection(this,false){
            private boolean valid(){return composition==local;}
            @Override public boolean setComposingText(CharSequence text,int cursor){
                if(!valid())return false;
                local.update(text,CompositorEngine.imeEpoch());return true;
            }
            @Override public boolean commitText(CharSequence text,int cursor){
                if(!valid())return false;
                long epoch=local.takeFinal();
                if(epoch==ImeComposition.CANCELLED)return false;
                return commitCharacters(text,epoch);
            }
            @Override public boolean finishComposingText(){
                // A finish/cancel signal is not a new committed candidate.
                if(!valid())return false;
                local.finish();return true;
            }
            @Override public boolean deleteSurroundingText(int before,int after){
                if(!valid()||before<0||after<0)return false;
                if(local.hasDraft()){local.deleteBefore(before);return true;}
                for(int i=0;i<Math.min(100,before);i++)tap(14);
                for(int i=0;i<Math.min(100,after);i++)tap(111);
                return true;
            }
            @Override public boolean sendKeyEvent(KeyEvent e){return valid()&&(forward(e)||super.sendKeyEvent(e));}
            @Override public void closeConnection(){
                if(valid()){local.cancel();composition=null;}
                super.closeConnection();
            }
        };
    }
    @Override protected void onFocusChanged(boolean focused,int direction,android.graphics.Rect previous){
        if(!focused)release();super.onFocusChanged(focused,direction,previous);
    }
    void showKeyboard(){requestFocus();((InputMethodManager)getContext().getSystemService(Context.INPUT_METHOD_SERVICE)).showSoftInput(this,InputMethodManager.SHOW_IMPLICIT);}
}
