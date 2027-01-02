// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
import android.content.Context;
import java.io.*;
import java.net.*;
import java.nio.file.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.HexFormat;

final class HangoverInstall {
    static final long SIZE=339589120L;
    static final String SHA="09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793";
    static final String URL_STRING="https://github.com/piperella/Piperella-Hangover-Bionic/releases/download/hangover-bionic-11.9-build19/hangover-bionic-aarch64.tar";
    static { System.loadLibrary("wine_cellar_core"); }
    static native String nativeInstall(String archive,String dest) throws IOException;
    interface Progress{void message(String message);}
    static void links(Context c,File root) throws IOException{
        Path target=root.toPath().toAbsolutePath().normalize();
        Files.createDirectories(target);
        Path nativeDir=Paths.get(c.getApplicationInfo().nativeLibraryDir).toRealPath();
        try(BufferedReader in=new BufferedReader(new InputStreamReader(c.getAssets().open("native-layout.tsv"),StandardCharsets.UTF_8))){
            for(String line;(line=in.readLine())!=null;){
                String[] fields=line.split("\t",2);
                if(fields.length!=2||!fields[0].startsWith("usr/")||!fields[1].matches("libcellar_ho[A-Za-z0-9_.]+\\.so"))throw new IOException("Invalid packaged native map");
                Path dst=target.resolve(fields[0]).normalize(),src=nativeDir.resolve(fields[1]);
                if(!dst.startsWith(target)||!Files.isRegularFile(src,LinkOption.NOFOLLOW_LINKS))throw new IOException("Invalid native path "+fields[0]);
                Files.createDirectories(dst.getParent());
                if(Files.exists(dst,LinkOption.NOFOLLOW_LINKS)){
                    if(!Files.isSymbolicLink(dst)||!Files.readSymbolicLink(dst).equals(src))throw new IOException("Native layout conflict");
                }else Files.createSymbolicLink(dst,src);
            }
        }
    }
    static void preflightNls(Context c,File root)throws IOException{
        Path target=root.toPath().resolve("usr/opt/hangover-wine/share/wine/nls");
        Files.createDirectories(target);
        String[] names=c.getAssets().list("preflight-nls");
        if(names==null||names.length<60)throw new IOException("Missing packaged NLS tables");
        for(String name:names){
            if(!name.matches("[A-Za-z0-9_]+\\.nls"))throw new IOException("Invalid NLS asset");
            try(InputStream in=c.getAssets().open("preflight-nls/"+name)){
                Files.copy(in,target.resolve(name),StandardCopyOption.REPLACE_EXISTING);
            }
        }
        for(String name:new String[]{"locale.nls","l_intl.nls","sortdefault.nls"})
            if(!Files.isRegularFile(target.resolve(name)))throw new IOException("Missing "+name);
    }
    static File prepare(Context c,Progress progress)throws Exception{
        File root=new File(c.getFilesDir(),"ho-data");
        File ready=new File(root,".verified-hangover-data");
        if(ready.isFile()&&new String(Files.readAllBytes(ready.toPath()),StandardCharsets.UTF_8).equals(SHA)){
            links(c,root);progress.message("DATA_INSTALL=CACHED");return root;
        }
        if(root.exists())throw new IOException("Unverified data folder exists; not overwriting");
        File archive=new File(c.getFilesDir(),"ho-build19.tar");
        if(!archive.isFile()||archive.length()!=SIZE){
            File partial=new File(c.getFilesDir(),"ho-build19.partial");
            URL url=new URL(URL_STRING);
            HttpURLConnection conn=null;
            for(int i=0;i<7;i++){
                if(!"https".equals(url.getProtocol()))throw new IOException("Non-HTTPS redirect");
                conn=(HttpURLConnection)url.openConnection();conn.setInstanceFollowRedirects(false);
                conn.setConnectTimeout(20000);conn.setReadTimeout(60000);
                int status=conn.getResponseCode();
                if(status>=300&&status<400){String to=conn.getHeaderField("Location");conn.disconnect();if(to==null)throw new IOException("No redirect location");url=new URL(url,to);continue;}
                if(status!=200)throw new IOException("HTTP "+status);
                break;
            }
            if(conn==null||conn.getResponseCode()!=200)throw new IOException("Unexpected download response");
            long declared=conn.getContentLengthLong();if(declared>=0&&declared!=SIZE)throw new IOException("Wrong download length");
            MessageDigest sha=MessageDigest.getInstance("SHA-256");long total=0;int prior=-1;
            try(InputStream in=new BufferedInputStream(conn.getInputStream());OutputStream out=new BufferedOutputStream(new FileOutputStream(partial))){
                byte[] b=new byte[65536];for(int n;(n=in.read(b))!=-1;){
                    total+=n;if(total>SIZE)throw new IOException("Oversized archive");
                    sha.update(b,0,n);out.write(b,0,n);
                    int percent=(int)(total*100/SIZE/10)*10;
                    if(percent!=prior){prior=percent;progress.message("DOWNLOAD="+percent+"%");}
                }
            }finally{conn.disconnect();}
            if(total!=SIZE||!HexFormat.of().formatHex(sha.digest()).equals(SHA))throw new IOException("Archive SHA-256 mismatch");
            Files.move(partial.toPath(),archive.toPath(),StandardCopyOption.REPLACE_EXISTING);
        }
        progress.message("VERIFY_AND_EXTRACT=START (约 2.2 GB 数据)");
        progress.message(nativeInstall(archive.getAbsolutePath(),root.getAbsolutePath()));
        links(c,root);
        progress.message("NATIVE_LINKS=PASS");
        return root;
    }
}
