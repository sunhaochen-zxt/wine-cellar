// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.util.Locale;
import java.util.Set;
import java.util.function.LongConsumer;
import javax.net.ssl.HttpsURLConnection;

/** Explicit, pinned publisher download; never accepts arbitrary remote URLs. */
public final class WineDownload {
    public static final String URL="https://github.com/Kron4ek/Wine-Builds/releases/download/10.0/wine-10.0-amd64-wow64.tar.xz";
    private static final Set<String> HOSTS=Set.of("github.com","release-assets.githubusercontent.com","objects.githubusercontent.com");
    private WineDownload() {}

    static boolean allowed(URI uri) {
        return "https".equalsIgnoreCase(uri.getScheme())&&uri.getHost()!=null&&
            HOSTS.contains(uri.getHost().toLowerCase(Locale.ROOT))&&
            uri.getUserInfo()==null&&(uri.getPort()==-1||uri.getPort()==443);
    }
    @FunctionalInterface interface ConnectionFactory {
        HttpsURLConnection open(URI uri) throws IOException;
    }
    public static void fetch(Path archive,LongConsumer progress) throws Exception {
        fetch(archive,progress,uri->(HttpsURLConnection)uri.toURL().openConnection());
    }
    public static void fetchBionic(Path archive,LongConsumer progress) throws Exception {
        fetchPinned(archive,progress,uri->(HttpsURLConnection)uri.toURL().openConnection(),
            WcpArchive.URL,WcpArchive.SIZE,WcpArchive.SHA256);
    }
    static void fetch(Path archive,LongConsumer progress,ConnectionFactory factory) throws Exception {
        fetchPinned(archive,progress,factory,URL,WineArchive.ARCHIVE_SIZE,WineArchive.SHA256);
    }
    static void fetchPinned(Path archive,LongConsumer progress,ConnectionFactory factory,String url,long expectedSize,String expectedSha) throws Exception {
        URI uri=URI.create(url);
        for(int redirects=0;redirects<=5;redirects++) {
            if(!allowed(uri))throw new IOException("Unexpected download redirect host");
            HttpsURLConnection conn=factory.open(uri);
            conn.setInstanceFollowRedirects(false);
            conn.setConnectTimeout(15000);conn.setReadTimeout(30000);
            conn.setRequestProperty("Accept-Encoding","identity");
            conn.setRequestProperty("User-Agent","WineCellar-WineProbe/0.2");
            try {
                int status=conn.getResponseCode();
                if(status==301||status==302||status==303||status==307||status==308) {
                    String next=conn.getHeaderField("Location");
                    if(next==null)throw new IOException("Download redirect missing Location");
                    uri=uri.resolve(next);
                    continue;
                }
                if(status!=200)throw new IOException("Download HTTP "+status);
                long size=conn.getContentLengthLong();
                if(size>=0&&size!=expectedSize)throw new IOException("Unexpected download Content-Length");
                try(InputStream in=new BufferedInputStream(conn.getInputStream())) {
                    WineArchive.verifyCopy(in,archive,progress,expectedSize,expectedSha);
                }
                return;
            } finally {conn.disconnect();}
        }
        throw new IOException("Too many download redirects");
    }
    public static void main(String[] args) throws Exception {
        fetch(Path.of(args[0]),n->System.out.println("downloaded="+n));
        System.out.println("WINE_NETWORK_DOWNLOAD_SHA256=PASS");
    }
}
