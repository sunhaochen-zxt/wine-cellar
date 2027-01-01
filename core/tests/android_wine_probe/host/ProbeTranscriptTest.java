// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

public class ProbeTranscriptTest {
    public static void main(String[] args) {
        ProbeTranscript t=new ProbeTranscript();
        t.reset("android_api=37\n");
        t.detail("[BOX64] huge startup output\n".repeat(25000));
        String pass=ProbeTranscript.result("wine_pe64",true,0,"noise\nCELLAR_WINE_PE64=PASS","CELLAR_WINE_PE64=PASS");
        t.append(pass);
        String fail=ProbeTranscript.result("wineboot",false,-1,"noise\nerr: one\nerr: two\nerr: three\nerr: four","marker");
        t.append(fail);
        if(!pass.equals("wine_pe64=PASS (exit=0)\n"))throw new AssertionError(pass);
        if(!fail.contains("timeout")||fail.contains("err: one")||!fail.contains("err: four"))throw new AssertionError(fail);
        if(t.summaryText().contains("[BOX64]")||!t.detailText().contains("[BOX64]")||t.detailText().length()>400*1024)throw new AssertionError("report bounds");
        if(ProbeTranscript.passed(true,0,"no marker","PASS"))throw new AssertionError("missing marker accepted");
        if(!ProbeTranscript.result("wine_pe32",true,0,"noise","PASS").contains("Expected success marker missing"))throw new AssertionError("missing marker detail");
        t.reset("next\n");if(!t.summaryText().equals("next\n")||!t.detailText().equals("next\n"))throw new AssertionError("reset");
        System.out.println("PROBE_TRANSCRIPT=PASS");
    }
}
