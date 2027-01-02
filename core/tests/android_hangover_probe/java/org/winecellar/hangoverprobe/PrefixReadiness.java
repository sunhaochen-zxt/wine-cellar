// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.LinkOption;

/** Disk persistence is a checkpoint, not a substitute for a live reg query. */
final class PrefixReadiness {
    static boolean persisted(File prefix){
        for(String name:new String[]{"system.reg","user.reg"}){
            File f=new File(prefix,name);
            if(!Files.isRegularFile(f.toPath(),LinkOption.NOFOLLOW_LINKS)||f.length()==0)return false;
        }
        return true;
    }
}
