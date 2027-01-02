// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import java.nio.file.*;
import java.util.*;
import java.io.IOException;

/** Host JVM smoke test using the three exact upstream archives; no execution. */
public final class RunnerCatalogTest {
    private static void check(boolean value,String description){if(!value)throw new AssertionError(description);}
    private static List<Map<String,Object>> runners(Path root,boolean enabled)throws Exception{
        return PinnedRuntimeDownload.catalog(root,enabled).stream().filter(row->"runner".equals(row.get("kind"))).toList();
    }
    public static void main(String[] args)throws Exception {
        if(args.length!=3)throw new IllegalArgumentException("Pass GameNative, DroidDeck, Hangover assets");
        Path root=Files.createTempDirectory("cellar-catalog-test-");
        try {
            var before=runners(root,true);
            check(before.size()==3,"three entries");
            Set<String> ids=new HashSet<>();
            for(int i=0;i<before.size();i++){
                var row=before.get(i);
                String id=(String)row.get("id");
                check(ids.add(id),"unique catalog ID");
                check(Boolean.FALSE.equals(row.get("downloaded")),"no spontaneous download");
                check(Boolean.valueOf(i==0).equals(row.get("canInstall")),"only Box64 runner can install");
                var entry=PinnedRuntimeDownload.entry(id);
                Path dest=root.resolve("runner-inbox").resolve(entry.file);
                Files.copy(Path.of(args[i]),dest);
                check(PinnedRuntimeDownload.download(root,id).equals(dest),"exact cached download reused");
            }
            var after=runners(root,false);
            for(var row:after){check(Boolean.TRUE.equals(row.get("downloaded")),"verified official archive");check(Boolean.FALSE.equals(row.get("canInstall")),"no translator / no install");}
            var droid=PinnedRuntimeDownload.entry("droiddeck-11.0-19.1-v21");
            Path path=root.resolve("runner-inbox").resolve(droid.file);
            try(var out=Files.newByteChannel(path,StandardOpenOption.WRITE)){out.write(java.nio.ByteBuffer.wrap(new byte[]{0}));}
            check(Boolean.FALSE.equals(runners(root,true).get(1).get("downloaded")),"same-size corrupt archive rejected");
            Files.delete(path);Files.createSymbolicLink(path,Path.of(args[1]).toAbsolutePath());
            check(Boolean.FALSE.equals(runners(root,true).get(1).get("downloaded")),"symlink rejected");
            try {PinnedRuntimeDownload.download(root,"../../arbitrary");throw new AssertionError("unknown ID accepted");}catch(IOException expected){}
            System.out.println("CATALOG PASS: 3 real assets; sha/size, cache, corruption, symlink, ID & readiness checks");
        } finally {
            try(var paths=Files.walk(root)){for(var path:paths.sorted(Comparator.reverseOrder()).toList())Files.delete(path);}
        }
    }
}
