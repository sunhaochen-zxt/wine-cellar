// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.Locale;
import java.util.List;
import java.util.ArrayList;
import java.util.Map;
import java.util.LinkedHashMap;
import java.util.Set;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Collections;
import javax.net.ssl.HttpsURLConnection;

/** Application-owned transport for pinned independent components. Cache-only entries are never loaded. */
final class PinnedRuntimeDownload {
    static final class Entry {
        final String id, name, kind, abi, display, file, url, sha, runtimeId;
        final long size;
        Entry(String id,String name,String abi,String display,String file,String url,String sha,long size,String runtimeId) {
            this(id,name,"runner",abi,display,file,url,sha,size,runtimeId);
        }
        Entry(String id,String name,String kind,String abi,String display,String file,String url,String sha,long size,String runtimeId) {
            this.id=id;this.name=name;this.kind=kind;this.abi=abi;this.display=display;this.file=file;
            this.url=url;this.sha=sha;this.size=size;this.runtimeId=runtimeId;
        }
    }
    private static final List<Entry> ENTRIES=Collections.unmodifiableList(Arrays.asList(
        new Entry("gamenative-11.0-3","GameNative Proton 11.0-3","x86-64 · Bionic · Box64","X11","bionic-proton.wcp.xz",
            "https://github.com/GameNative/proton-wine/releases/download/proton-11.0-3-20261229/proton-wine-11.0-3-x86_64.wcp.xz",
            "aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542",78337732L,
            "managed-aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542"),
        new Entry("droiddeck-11.0-19.1-v21","DroidDeck Proton 11.0-19.1 (v21)","ARM64EC · Bionic · FEX","Wayland · Turnip","droiddeck-11.0-19.1-v21.wcp",
            "https://github.com/The412Banner/winlator-contents/releases/download/bionic-layers-20261222-v21/DroidDeck-proton-11.0-19.1-arm64ec.wcp",
            "a49551e04207c15f3df789e9620e9e2528f57223ddab78b6e237f5c7ca0378e6",101697470L,null),
        new Entry("hangover-11.9-build19","Piperella Hangover 11.9 (build 19)","AArch64 · Bionic · FEX/WoW64","Wayland","hangover-11.9-build19.tar",
            "https://github.com/piperella/Piperella-Hangover-Bionic/releases/download/hangover-bionic-11.9-build19/hangover-bionic-aarch64.tar",
            "09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793",339589120L,null),
        new Entry("dxvk-2.6.2","DXVK 2.6.2","dxvk","x86/x64 Windows PE","Vulkan","dxvk-2.6.2.tar.gz","https://github.com/doitsujin/dxvk/releases/download/v2.6.2/dxvk-2.6.2.tar.gz","17761876556afd55736cb895d184f5a1c55d43350f1b1e3b129f8d28706d7992",10107492L,null),
        new Entry("dxvk-3.1.1","DXVK 3.1.1","dxvk","x86/x64 Windows PE","Vulkan","dxvk-3.1.1.tar.gz","https://github.com/doitsujin/dxvk/releases/download/v3.1.1/dxvk-3.1.1.tar.gz","40565b4a724aadc4433fa4e010b4b23916d9b1f1baeee64e17186db94f54e608",18041512L,null),
        new Entry("dxvk-3.2.1","DXVK 3.2.1","dxvk","x86/x64 Windows PE","Vulkan","dxvk-3.2.1.tar.gz","https://github.com/doitsujin/dxvk/releases/download/v3.2.1/dxvk-3.2.1.tar.gz","18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c",18671440L,null),
        new Entry("vkd3d-proton-3.1","VKD3D-Proton 3.1","vkd3d","x86/x64 Windows PE","Vulkan","vkd3d-proton-3.1.tar.zst","https://github.com/HansKristian-Work/vkd3d-proton/releases/download/v3.1/vkd3d-proton-3.1.tar.zst","b85ea8219b71093a3924913dd7aae6172333dc0c069983ed510816d67f02120b",5665978L,null),
        new Entry("vkd3d-proton-3.2","VKD3D-Proton 3.2","vkd3d","x86/x64 Windows PE","Vulkan","vkd3d-proton-3.2.tar.zst","https://github.com/HansKristian-Work/vkd3d-proton/releases/download/v3.2/vkd3d-proton-3.2.tar.zst","48c7bec7ce0846d045d97998a66a9d1a34bc7643ef6dae75a3cb81e810d08d9b",5739576L,null),
        new Entry("turnip-26.2-stable-v2","Turnip Mesa 26.2 Stable V2","driver","ARM64 · Adreno · API 28+","Vulkan 1.4.335","stable-turnip-V2.zip","https://github.com/whitebelyash/AdrenoToolsDrivers/releases/download/stu_v2/stable-turnip-V2.zip","426846964f9b9c3f182b9298a805e85c1f062a590f622cf4ddc9b0b5934a581e",2658864L,null),
        new Entry("turnip-25.3-bbdd688","Turnip Mesa 25.3 devel bbdd688","driver","ARM64 · Adreno 7xx · API 27+","Vulkan 1.4.328","turnip_Oct-11-2025_bbdd688.zip","https://github.com/Weab-chan/freedreno_turnip-CI/releases/download/25.3.0-devel_bbdd688/turnip_Oct-11-2025_bbdd688.zip","2c49537d049fdfc9efa09f8f242c72596d4e1d059212a0c60681c3248674dcd6",3372882L,null)
    ));
    static Entry entry(String id)throws IOException{
        for(Entry e:ENTRIES)if(e.id.equals(id))return e;
        throw new IOException("Unknown pinned Android component");
    }
    private static boolean verified(Path path,Entry e)throws Exception{
        return Files.isRegularFile(path,LinkOption.NOFOLLOW_LINKS)&&Files.size(path)==e.size&&hash(path).equals(e.sha);
    }
    static List<Map<String,Object>> catalog(Path root,boolean box64)throws Exception{
        List<Map<String,Object>> result=new ArrayList<>();
        for(Entry e:ENTRIES){
            Map<String,Object> item=new LinkedHashMap<>();
            Path inbox=checkedInbox(root,e.kind);
            item.put("id",e.id);item.put("name",e.name);item.put("kind",e.kind);item.put("abi",e.abi);item.put("display",e.display);
            item.put("size",e.size);item.put("runtimeId",e.runtimeId);
            item.put("downloaded",verified(inbox.resolve(e.file),e));
            item.put("canInstall",e.runtimeId!=null&&box64);
            result.add(item);
        }
        return result;
    }
    private static void plainDirectory(Path path)throws IOException{
        Files.createDirectories(path);
        if(!Files.isDirectory(path,LinkOption.NOFOLLOW_LINKS))throw new IOException("Unsafe component inbox");
    }
    static Path checkedInbox(Path root,String kind)throws IOException{
        plainDirectory(root);
        if(kind.equals("runner")){
            Path inbox=root.resolve("runner-inbox");plainDirectory(inbox);return inbox;
        }
        if(!Set.of("dxvk","vkd3d","driver").contains(kind))throw new IOException("Unknown component kind");
        Path base=root.resolve("android-component-inbox");plainDirectory(base);
        Path inbox=base.resolve(kind);plainDirectory(inbox);return inbox;
    }
    private static final Set<String> HOSTS=Collections.unmodifiableSet(new HashSet<>(Arrays.asList("github.com","release-assets.githubusercontent.com","objects.githubusercontent.com")));
    private PinnedRuntimeDownload(){}
    private static boolean allowed(URI u){return "https".equalsIgnoreCase(u.getScheme())&&u.getHost()!=null&&HOSTS.contains(u.getHost().toLowerCase(Locale.ROOT))&&u.getUserInfo()==null&&(u.getPort()==-1||u.getPort()==443);}
    static Path download(Path root,String id)throws Exception{
        Entry e=entry(id);Path inbox=checkedInbox(root,e.kind);Path finalFile=inbox.resolve(e.file);
        if(verified(finalFile,e))return finalFile;
        Path part=Files.createTempFile(inbox,".download-",".part");
        try{
            fetch(part,e);
            Files.move(part,finalFile,StandardCopyOption.ATOMIC_MOVE,StandardCopyOption.REPLACE_EXISTING);
            return finalFile;
        }finally{Files.deleteIfExists(part);}
    }
    private static String digest(MessageDigest md){StringBuilder b=new StringBuilder();for(byte x:md.digest())b.append(String.format(Locale.ROOT,"%02x",x&255));return b.toString();}
    private static String hash(Path p)throws Exception{
        MessageDigest md=MessageDigest.getInstance("SHA-256");try(InputStream in=Files.newInputStream(p)){byte[] b=new byte[65536];for(int n;(n=in.read(b))!=-1;)md.update(b,0,n);}return digest(md);
    }
    private static void fetch(Path part,Entry e)throws Exception{
        URI uri=URI.create(e.url);
        for(int i=0;i<=5;i++){
            if(!allowed(uri))throw new IOException("Unsafe runner download redirect");
            HttpsURLConnection c=(HttpsURLConnection)uri.toURL().openConnection();
            c.setInstanceFollowRedirects(false);c.setConnectTimeout(15000);c.setReadTimeout(30000);
            c.setRequestProperty("Accept-Encoding","identity");c.setRequestProperty("User-Agent","WineCellar/Android");
            try{
                int status=c.getResponseCode();
                if(status==301||status==302||status==303||status==307||status==308){String next=c.getHeaderField("Location");if(next==null)throw new IOException("Missing redirect location");uri=uri.resolve(next);continue;}
                if(status!=200)throw new IOException("Runner HTTP "+status);
                long size=c.getContentLengthLong();if(size>=0&&size!=e.size)throw new IOException("Unexpected runner Content-Length");
                MessageDigest md=MessageDigest.getInstance("SHA-256");long total=0;
                try(InputStream in=c.getInputStream();OutputStream out=Files.newOutputStream(part,StandardOpenOption.TRUNCATE_EXISTING)){
                    byte[] b=new byte[65536];for(int n;(n=in.read(b))!=-1;){total+=n;if(total>e.size)throw new IOException("Runner exceeds declared size");md.update(b,0,n);out.write(b,0,n);}
                }
                if(total!=e.size||!digest(md).equals(e.sha))throw new IOException("Runner SHA-256 mismatch");
                return;
            }finally{c.disconnect();}
        }
        throw new IOException("Too many runner redirects");
    }
}
