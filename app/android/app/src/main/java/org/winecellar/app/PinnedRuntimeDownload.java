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

/** Application-owned transport. Rust independently verifies the staging copy. */
final class PinnedRuntimeDownload {
    static final class Entry {
        final String id, name, abi, display, file, url, sha, runtimeId;
        final long size;
        Entry(String id,String name,String abi,String display,String file,String url,String sha,long size,String runtimeId) {
            this.id=id;this.name=name;this.abi=abi;this.display=display;this.file=file;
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
            "09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793",339589120L,null)
    ));
    static Entry entry(String id)throws IOException{
        for(Entry e:ENTRIES)if(e.id.equals(id))return e;
        throw new IOException("Unknown pinned Android runner");
    }
    private static boolean verified(Path path,Entry e)throws Exception{
        return Files.isRegularFile(path,LinkOption.NOFOLLOW_LINKS)&&Files.size(path)==e.size&&hash(path).equals(e.sha);
    }
    static List<Map<String,Object>> catalog(Path root,boolean box64)throws Exception{
        Path inbox=checkedInbox(root);List<Map<String,Object>> result=new ArrayList<>();
        for(Entry e:ENTRIES){
            Map<String,Object> item=new LinkedHashMap<>();
            item.put("id",e.id);item.put("name",e.name);item.put("abi",e.abi);item.put("display",e.display);
            item.put("size",e.size);item.put("runtimeId",e.runtimeId);
            item.put("downloaded",verified(inbox.resolve(e.file),e));
            item.put("canInstall",e.runtimeId!=null&&box64);
            result.add(item);
        }
        return result;
    }
    private static Path checkedInbox(Path root)throws IOException{
        Files.createDirectories(root);Path inbox=root.resolve("runner-inbox");Files.createDirectories(inbox);
        if(Files.isSymbolicLink(root)||Files.isSymbolicLink(inbox))throw new IOException("Unsafe runner inbox");
        return inbox;
    }
    private static final Set<String> HOSTS=Collections.unmodifiableSet(new HashSet<>(Arrays.asList("github.com","release-assets.githubusercontent.com","objects.githubusercontent.com")));
    private PinnedRuntimeDownload(){}
    private static boolean allowed(URI u){return "https".equalsIgnoreCase(u.getScheme())&&u.getHost()!=null&&HOSTS.contains(u.getHost().toLowerCase(Locale.ROOT))&&u.getUserInfo()==null&&(u.getPort()==-1||u.getPort()==443);}
    static Path download(Path root,String id)throws Exception{
        Entry e=entry(id);Path inbox=checkedInbox(root);Path finalFile=inbox.resolve(e.file);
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
