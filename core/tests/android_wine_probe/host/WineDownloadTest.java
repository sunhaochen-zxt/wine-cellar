// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

import java.io.*;
import java.net.*;
import java.nio.file.*;
import javax.net.ssl.HttpsURLConnection;
import java.security.cert.Certificate;
import java.util.concurrent.atomic.AtomicInteger;

/** JVM transport fixture; the genuine pinned archive is used for all data checks. */
public final class WineDownloadTest {
    static final class Reply extends HttpsURLConnection {
        final int status; final String location; final long size; final Path data;
        Reply(URI uri,int status,String location,long size,Path data) throws IOException {
            super(uri.toURL());this.status=status;this.location=location;this.size=size;this.data=data;
        }
        @Override public int getResponseCode(){return status;}
        @Override public String getHeaderField(String name){return name.equalsIgnoreCase("Location")?location:null;}
        @Override public long getContentLengthLong(){return size;}
        @Override public InputStream getInputStream() throws IOException{return Files.newInputStream(data);}
        @Override public void connect(){}
        @Override public void disconnect(){}
        @Override public boolean usingProxy(){return false;}
        @Override public String getCipherSuite(){return "fixture";}
        @Override public Certificate[] getLocalCertificates(){return null;}
        @Override public Certificate[] getServerCertificates(){return null;}
    }
    static void reject(Path target,WineDownload.ConnectionFactory factory) throws Exception {
        try { WineDownload.fetch(target,n->{},factory); }
        catch(IOException expected){return;}
        throw new AssertionError("Unexpected success: "+target);
    }
    public static void main(String[] args) throws Exception {
        Path original=Path.of(args[0]),work=Files.createTempDirectory(Path.of(args[1]),"download-fixture-");
        try {
            AtomicInteger requests=new AtomicInteger();
            Path good=work.resolve("good.tar.xz");
            WineDownload.fetch(good,n->{},uri->{
                if(requests.getAndIncrement()==0)return new Reply(uri,302,"https://release-assets.githubusercontent.com/fixture",0,null);
                return new Reply(uri,200,null,Files.size(original),original);
            });
            if(requests.get()!=2||Files.mismatch(good,original)!=-1)throw new AssertionError("Valid payload mismatch");
            String[] redirects={"http://github.com/test","https://evil.invalid/test","https://github.com@evil.invalid/test","https://github.com:444/test"};
            for(int i=0;i<redirects.length;i++){
                final String location=redirects[i];
                AtomicInteger count=new AtomicInteger();
                reject(work.resolve("redirect"+i),uri->{if(count.getAndIncrement()!=0)throw new AssertionError("Unsafe request made");return new Reply(uri,302,location,0,null);});
            }
            reject(work.resolve("wrong-length"),uri->new Reply(uri,200,null,1,original));
            Path altered=work.resolve("short");Files.writeString(altered,"corrupt");
            reject(work.resolve("bad-hash"),uri->new Reply(uri,200,null,-1,altered));
            reject(work.resolve("loop"),uri->new Reply(uri,302,"https://github.com/test",0,null));
            System.out.println("WINE_DOWNLOAD_FIXTURE=PASS (valid HTTPS redirect, exact archive, unsafe redirects, wrong length, corrupt input, redirect loop)");
        }finally{try(var s=Files.walk(work)){for(Path p:s.sorted(java.util.Comparator.reverseOrder()).toArray(Path[]::new))Files.deleteIfExists(p);}}
    }
}
