// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
import java.nio.file.*;
public class PrefixReadinessTest {
    public static void main(String[] args)throws Exception{
        Path p=Files.createTempDirectory("cellar-prefix-");
        try{
            if(PrefixReadiness.persisted(p.toFile()))throw new AssertionError("empty");
            Files.write(p.resolve("system.reg"),new byte[]{1});
            if(PrefixReadiness.persisted(p.toFile()))throw new AssertionError("partial");
            Files.createFile(p.resolve("user.reg"));
            if(PrefixReadiness.persisted(p.toFile()))throw new AssertionError("zero length");
            Files.write(p.resolve("user.reg"),new byte[]{1});
            if(!PrefixReadiness.persisted(p.toFile()))throw new AssertionError("both written");
            Files.delete(p.resolve("user.reg"));
            Files.createSymbolicLink(p.resolve("user.reg"),p.resolve("system.reg"));
            if(PrefixReadiness.persisted(p.toFile()))throw new AssertionError("symlink");
            System.out.println("PREFIX_PERSISTENCE=PASS checks=5");
        }finally{
            Files.deleteIfExists(p.resolve("user.reg"));Files.deleteIfExists(p.resolve("system.reg"));Files.delete(p);
        }
    }
}
