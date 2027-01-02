// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;
import java.nio.file.*;
import java.util.*;
import java.io.*;
/** Exact public archive cache tests; no downloaded ELF is loaded or executed. */
public final class ComponentCatalogTest {
    private static void check(boolean value,String reason){if(!value)throw new AssertionError(reason);}
    public static void main(String[] args)throws Exception{
        Path assets=Path.of(args[0]),root=Files.createTempDirectory("cellar-components-");
        try{
            var before=PinnedRuntimeDownload.catalog(root,true);
            check(before.size()==10,"3 runners + 7 independent components");
            Set<String> ids=new HashSet<>();
            Map<String,Integer> counts=new HashMap<>();
            for(var row:before){
                String id=(String)row.get("id"),kind=(String)row.get("kind");
                check(ids.add(id),"unique package IDs");counts.merge(kind,1,Integer::sum);
                check(Boolean.FALSE.equals(row.get("downloaded")),"no implicit download");
                if(kind.equals("runner"))continue;
                check(Boolean.FALSE.equals(row.get("canInstall")),"no premature activation");
                var e=PinnedRuntimeDownload.entry(id);
                Path cache=PinnedRuntimeDownload.checkedInbox(root,kind).resolve(e.file);
                Files.copy(assets.resolve(e.file),cache);
                check(PinnedRuntimeDownload.download(root,id).equals(cache),"valid independent cached archive");
            }
            check(counts.equals(Map.of("runner",3,"dxvk",3,"vkd3d",2,"driver",2)),"component groups");
            var after=PinnedRuntimeDownload.catalog(root,true);
            check(after.stream().filter(r->!"runner".equals(r.get("kind"))).allMatch(r->Boolean.TRUE.equals(r.get("downloaded"))),"all seven archives verified");
            var e=PinnedRuntimeDownload.entry("turnip-26.2-stable-v2");
            Path bad=PinnedRuntimeDownload.checkedInbox(root,e.kind).resolve(e.file);
            try(var channel=Files.newByteChannel(bad,StandardOpenOption.WRITE)){channel.write(java.nio.ByteBuffer.wrap(new byte[]{0}));}
            check(PinnedRuntimeDownload.catalog(root,true).stream().filter(r->e.id.equals(r.get("id"))).noneMatch(r->Boolean.TRUE.equals(r.get("downloaded"))),"same-size corruption rejected");
            Path driver=bad.getParent();try(var list=Files.list(driver)){for(Path f:list.toList())Files.delete(f);}Files.delete(driver);
            Files.createSymbolicLink(driver,assets.toAbsolutePath());
            try{PinnedRuntimeDownload.catalog(root,true);throw new AssertionError("symlink inbox");}catch(IOException expected){}
            System.out.println("ANDROID_COMPONENT_CATALOG=PASS 7 genuine artifacts: 3 DXVK, 2 VKD3D, 2 Turnip; integrity, groups, no activation, symlink rejection");
        }finally{try(var paths=Files.walk(root)){for(Path p:paths.sorted(Comparator.reverseOrder()).toList())Files.delete(p);}}
    }
}
