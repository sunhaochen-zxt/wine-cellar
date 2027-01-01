// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

import java.util.Locale;

/** Small report for device testing; detailed bounded logs remain available separately. */
public final class ProbeTranscript {
    private static final int MAX_DETAIL=400*1024;
    private final StringBuilder summary=new StringBuilder(),detail=new StringBuilder();
    public synchronized void reset(String header){summary.setLength(0);detail.setLength(0);append(header);}
    public synchronized void append(String line){summary.append(line);detail(line);}
    public synchronized void detail(String line){
        detail.append(line);
        if(detail.length()>MAX_DETAIL)detail.delete(0,detail.length()-MAX_DETAIL);
    }
    public synchronized String summaryText(){return summary.toString();}
    public synchronized String detailText(){return detail.toString();}
    public static boolean passed(boolean exited,int code,String log,String marker){
        return exited&&code==0&&(marker==null||log.contains(marker));
    }
    public static String result(String name,boolean exited,int code,String log,String marker){
        boolean ok=passed(exited,code,log,marker);
        String line=name+"="+(ok?"PASS":"FAIL")+" (exit="+code+(exited?"":", timeout")+")\n";
        if(ok)return line;
        // At most three useful lines, rather than thousands of Box64 startup lines.
        String[] all=log.split("\\R");StringBuilder errors=new StringBuilder();int count=0;
        for(int i=all.length-1;i>=0&&count<3;i--){
            String s=all[i].trim(),lower=s.toLowerCase(Locale.ROOT);
            if(lower.contains("err:")||lower.contains("error:")||lower.startsWith("wine:")||lower.startsWith("wineserver:")||lower.contains("segfault")||lower.contains("unhandled signal")){
                if(s.length()>240)s=s.substring(0,240)+"…";
                errors.insert(0,"  "+s+"\n");count++;
            }
        }
        if(count==0&&exited&&code==0&&marker!=null)errors.append("  Expected success marker missing.\n");
        return line+errors;
    }
}
