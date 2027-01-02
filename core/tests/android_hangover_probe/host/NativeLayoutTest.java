// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
import java.nio.file.*;
import java.io.IOException;
public class NativeLayoutTest{
    static void check(boolean b){if(!b)throw new AssertionError();}
    public static void main(String[] args)throws Exception{
        Path base=Paths.get(args[0]).toAbsolutePath().normalize(),install=base.resolve("data-app");
        Path old=install.resolve("~~old/org.winecellar.hangoverprobe-old/lib/arm64/libcellar_ho_wine.so");
        Path fresh=install.resolve("~~new/org.winecellar.hangoverprobe-new/lib/arm64/libcellar_ho_wine.so");
        Files.createDirectories(fresh.getParent());Files.write(fresh,new byte[]{1});
        Path links=base.resolve("links");Files.createDirectories(links);
        Path dst=links.resolve("wine");
        Files.createSymbolicLink(dst,old);check(!Files.exists(dst)); // dangling after update
        NativeLayout.ensureLink(dst,fresh,"org.winecellar.hangoverprobe",install);
        check(Files.isSymbolicLink(dst)&&Files.readSymbolicLink(dst).equals(fresh)&&Files.exists(dst));
        NativeLayout.ensureLink(dst,fresh,"org.winecellar.hangoverprobe",install);
        Path bad=links.resolve("unrelated");Files.createSymbolicLink(bad,install.resolve("~~bad/other.app-1/lib/arm64/libcellar_ho_wine.so"));
        try{NativeLayout.ensureLink(bad,fresh,"org.winecellar.hangoverprobe",install);throw new AssertionError("unrelated link overwritten");}
        catch(IOException expected){check(Files.isSymbolicLink(bad));}
        Path real=links.resolve("regular");Files.write(real,new byte[]{7});
        try{NativeLayout.ensureLink(real,fresh,"org.winecellar.hangoverprobe",install);throw new AssertionError("file overwritten");}
        catch(IOException expected){check(Files.readAllBytes(real)[0]==7);}
        System.out.println("NATIVE_RELINK=PASS");
    }
}
