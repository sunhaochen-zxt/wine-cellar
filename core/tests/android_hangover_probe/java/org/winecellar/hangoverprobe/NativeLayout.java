// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;

import java.io.IOException;
import java.nio.file.*;

/** Refresh only generated same-package native aliases after an APK update. */
final class NativeLayout {
    static void ensureLink(Path dst,Path src,String appId,Path installBase)throws IOException{
        if(!src.isAbsolute()||!Files.isRegularFile(src,LinkOption.NOFOLLOW_LINKS))throw new IOException("Native file unavailable");
        if(!Files.exists(dst,LinkOption.NOFOLLOW_LINKS)){
            Files.createSymbolicLink(dst,src);return;
        }
        if(!Files.isSymbolicLink(dst))throw new IOException("Native layout conflict: non-link");
        Path old=Files.readSymbolicLink(dst);
        if(old.equals(src))return;
        // Android rotates /data/app/~~.../<package>-.../lib/arm64 on update.
        // Permit only an absolute same-app alias with the exact same basename.
        Path arch=old.getParent(),lib=arch==null?null:arch.getParent(),packageDir=lib==null?null:lib.getParent();
        Path newArch=src.getParent();
        if(!old.isAbsolute()||!old.equals(old.normalize())||!old.startsWith(installBase)
            ||!old.getFileName().equals(src.getFileName())||arch==null||newArch==null
            ||!arch.getFileName().equals(newArch.getFileName())
            ||lib==null||!"lib".equals(lib.getFileName().toString())
            ||packageDir==null||!packageDir.getFileName().toString().startsWith(appId+"-"))
            throw new IOException("Native layout conflict: unrelated link");
        Path temp=Files.createTempFile(dst.getParent(),".cellar-relink-",".tmp");
        Files.delete(temp);
        try{
            Files.createSymbolicLink(temp,src);
            // Atomic rename preserves an existing alias if creation fails.
            Files.move(temp,dst,StandardCopyOption.ATOMIC_MOVE,StandardCopyOption.REPLACE_EXISTING);
        }finally{Files.deleteIfExists(temp);}
    }
}
