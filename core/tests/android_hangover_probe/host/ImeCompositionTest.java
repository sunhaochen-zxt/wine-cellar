// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
public class ImeCompositionTest {
    public static void main(String[] args){
        ImeComposition c=new ImeComposition();
        c.update("ni",11);c.update("nihao",12);
        if(c.takeFinal()!=11||c.takeFinal()!=0)throw new AssertionError("candidate once/original focus");
        c.update("x",21);c.cancel();
        if(c.takeFinal()!=ImeComposition.CANCELLED)throw new AssertionError("cancel");
        c.update("ni",31);c.finish();if(c.hasDraft()||c.takeFinal()!=31)throw new AssertionError("finish retains focus but emits no text");
        c.update("🍷",41);c.deleteBefore(1);if(c.hasDraft()||c.takeFinal()!=41)throw new AssertionError("codepoint deletion");
        c.update("ni",51);c.cancel();c.update("new",52);if(c.takeFinal()!=52)throw new AssertionError("new composition");
        System.out.println("IME_COMPOSITION=PASS checks=5");
    }
}
