// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.Locale;
import java.util.Set;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Collections;
import javax.net.ssl.HttpsURLConnection;

/** Application-owned transport. Rust independently verifies the staging copy. */
final class PinnedRuntimeDownload {
    private static final String URL="https://github.com/GameNative/proton-wine/releases/download/proton-11.0-3-20261229/proton-wine-11.0-3-x86_64.wcp.xz";
    private static final String SHA="aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542";
    private static final long SIZE=78337732L;
    private static final Set<String> HOSTS=Collections.unmodifiableSet(new HashSet<>(Arrays.asList("github.com","release-assets.githubusercontent.com","objects.githubusercontent.com")));
    private PinnedRuntimeDownload(){}
    private static boolean allowed(URI u){return "https".equalsIgnoreCase(u.getScheme())&&u.getHost()!=null&&HOSTS.contains(u.getHost().toLowerCase(Locale.ROOT))&&u.getUserInfo()==null&&(u.getPort()==-1||u.getPort()==443);}
    static Path download(Path root)throws Exception{
        Files.createDirectories(root);Path inbox=root.resolve("runner-inbox");Files.createDirectories(inbox);
        if(Files.isSymbolicLink(root)||Files.isSymbolicLink(inbox))throw new IOException("Unsafe runner inbox");
        Path finalFile=inbox.resolve("bionic-proton.wcp.xz");
        if(Files.isRegularFile(finalFile,LinkOption.NOFOLLOW_LINKS)&&Files.size(finalFile)==SIZE&&hash(finalFile).equals(SHA))return finalFile;
        Path part=Files.createTempFile(inbox,".download-",".part");
        try{
            fetch(part);
            Files.move(part,finalFile,StandardCopyOption.ATOMIC_MOVE,StandardCopyOption.REPLACE_EXISTING);
            return finalFile;
        }finally{Files.deleteIfExists(part);}
    }
    private static String digest(MessageDigest md){StringBuilder b=new StringBuilder();for(byte x:md.digest())b.append(String.format(Locale.ROOT,"%02x",x&255));return b.toString();}
    private static String hash(Path p)throws Exception{
        MessageDigest md=MessageDigest.getInstance("SHA-256");try(InputStream in=Files.newInputStream(p)){byte[] b=new byte[65536];for(int n;(n=in.read(b))!=-1;)md.update(b,0,n);}return digest(md);
    }
    private static void fetch(Path part)throws Exception{
        URI uri=URI.create(URL);
        for(int i=0;i<=5;i++){
            if(!allowed(uri))throw new IOException("Unsafe runner download redirect");
            HttpsURLConnection c=(HttpsURLConnection)uri.toURL().openConnection();
            c.setInstanceFollowRedirects(false);c.setConnectTimeout(15000);c.setReadTimeout(30000);
            c.setRequestProperty("Accept-Encoding","identity");c.setRequestProperty("User-Agent","WineCellar/Android");
            try{
                int status=c.getResponseCode();
                if(status==301||status==302||status==303||status==307||status==308){String next=c.getHeaderField("Location");if(next==null)throw new IOException("Missing redirect location");uri=uri.resolve(next);continue;}
                if(status!=200)throw new IOException("Runner HTTP "+status);
                long size=c.getContentLengthLong();if(size>=0&&size!=SIZE)throw new IOException("Unexpected runner Content-Length");
                MessageDigest md=MessageDigest.getInstance("SHA-256");long total=0;
                try(InputStream in=c.getInputStream();OutputStream out=Files.newOutputStream(part,StandardOpenOption.TRUNCATE_EXISTING)){
                    byte[] b=new byte[65536];for(int n;(n=in.read(b))!=-1;){total+=n;if(total>SIZE)throw new IOException("Runner exceeds declared size");md.update(b,0,n);out.write(b,0,n);}
                }
                if(total!=SIZE||!digest(md).equals(SHA))throw new IOException("Runner SHA-256 mismatch");
                return;
            }finally{c.disconnect();}
        }
        throw new IOException("Too many runner redirects");
    }
}
