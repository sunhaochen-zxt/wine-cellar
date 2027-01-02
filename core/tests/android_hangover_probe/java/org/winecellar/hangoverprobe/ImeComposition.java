// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;

/** Local candidate bookkeeping, independent of Android and Wayland JNI. */
final class ImeComposition {
    static final long CANCELLED=-1;
    private String draft="";
    private long epoch;
    private boolean cancelled;
    void update(CharSequence value,long focus){
        String next=value==null?"":value.toString();
        if(next.isEmpty()){finish();return;}
        if(draft.isEmpty()){epoch=focus;cancelled=false;}
        draft=next;
    }
    boolean hasDraft(){return !draft.isEmpty();}
    void deleteBefore(int count){
        if(count<=0)return;
        int points=draft.codePointCount(0,draft.length());
        draft=draft.substring(0,draft.offsetByCodePoints(0,Math.max(0,points-count)));
    }
    void finish(){draft="";} // never commit interim composition
    void cancel(){
        if(hasDraft()||epoch!=0)cancelled=true;
        draft="";
    }
    long takeFinal(){
        long result=cancelled?CANCELLED:epoch;
        cancelled=false;epoch=0;draft="";
        return result;
    }
}
