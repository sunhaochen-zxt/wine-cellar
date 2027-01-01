// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

import java.io.*;
import java.nio.file.*;
import java.util.*;
import org.tukaani.xz.XZInputStream;

/** Fixed publisher Android/Bionic WCP; no generic untrusted WCP installation. */
public final class WcpArchive {
    public static final String URL="https://github.com/GameNative/proton-wine/releases/download/proton-11.0-3-20261229/proton-wine-11.0-3-x86_64.wcp.xz";
    public static final long SIZE=78337732L;
    public static final String SHA256="aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542";
    private static final long MAX_CONTENT=410000000L, EXPECTED_CONTENT=398679820L;
    private static final Set<String> ALIASES=Set.of("winedbg","winepath","winemine","winecfg","wineconsole","regsvr32","msiexec","msidb","winefile","notepad","regedit","wineboot");
    private WcpArchive(){}
    private static String text(byte[] b,int off,int count) {
        int end=off;while(end<off+count&&b[end]!=0)end++;
        return new String(b,off,end-off,java.nio.charset.StandardCharsets.UTF_8);
    }
    private static long number(byte[] b,int off,int count)throws IOException {
        try{return Long.parseLong(text(b,off,count).trim(),8);}catch(NumberFormatException e){throw new IOException("Malformed tar field",e);}
    }
    private static void read(InputStream in,byte[] b)throws IOException {
        int off=0;while(off<b.length){int n=in.read(b,off,b.length-off);if(n<0)throw new EOFException();off+=n;}
    }
    private static void skip(InputStream in,long count)throws IOException {
        while(count>0){long n=in.skip(count);if(n<=0){if(in.read()<0)throw new EOFException();n=1;}count-=n;}
    }
    private static void copy(InputStream in,OutputStream out,long count)throws IOException {
        byte[] b=new byte[65536];while(count>0){int n=in.read(b,0,(int)Math.min(count,b.length));if(n<0)throw new EOFException();out.write(b,0,n);count-=n;}
    }
    private static boolean allZero(byte[] b){for(byte n:b)if(n!=0)return false;return true;}
    private static boolean expectedLink(String path,String target) {
        if(path.equals("bin/wine"))return target.equals("../lib/wine/x86_64-unix/wine");
        if(path.equals("bin/wine-preloader"))return target.equals("../lib/wine/x86_64-unix/wine-preloader");
        return path.startsWith("bin/")&&ALIASES.contains(path.substring(4))&&target.equals("wine");
    }
    public static void extractVerified(Path archive,Path dest)throws IOException {
        Path root=dest.toAbsolutePath().normalize();
        if(!Files.isDirectory(root)||Files.isSymbolicLink(root))throw new IOException("Invalid staging root");
        Set<String> seen=new HashSet<>();Map<Path,Path> links=new LinkedHashMap<>();long total=0;
        try(InputStream in=new BufferedInputStream(new XZInputStream(new BufferedInputStream(Files.newInputStream(archive)),128*1024))) {
            byte[] h=new byte[512];
            for(;;) {
                read(in,h);if(allZero(h)){read(in,h);if(!allZero(h))throw new IOException("Invalid tar trailer");break;}
                long checksum=0;for(int i=0;i<h.length;i++)checksum+=i>=148&&i<156?32:(h[i]&255);
                if(checksum!=number(h,148,8))throw new IOException("Tar checksum");
                long size=number(h,124,12),mode=number(h,100,8);int type=h[156]&255;
                String name=text(h,0,100);while(name.endsWith("/"))name=name.substring(0,name.length()-1);
                if(size<0||size>MAX_CONTENT||name.isEmpty()||name.startsWith("/")||name.contains("\\")||Arrays.asList(name.split("/")).contains("..")||Arrays.asList(name.split("/")).contains("."))throw new IOException("Invalid tar entry");
                String top=name.split("/")[0];if(!Set.of("bin","lib","share","profile.json","prefixPack.txz").contains(top))throw new IOException("Unknown WCP root");
                Path path=root.resolve(name).normalize();
                if(!path.startsWith(root)||!seen.add(name)||seen.size()>2300)throw new IOException("Invalid duplicate or excessive entry");
                if(type=='5'){if(size!=0)throw new IOException("Directory payload");Files.createDirectories(path);}
                else if(type=='2'){
                    String target=text(h,157,100);
                    if(size!=0||!expectedLink(name,target))throw new IOException("Unexpected WCP alias");
                    Path rel=Path.of(target);
                    if(rel.isAbsolute()||!path.getParent().resolve(rel).normalize().startsWith(root))throw new IOException("Escaping alias");
                    links.put(path,rel); // Defer until extraction is complete, so files cannot follow links.
                }else if(type=='0'||type==0){
                    total+=size;if(total>MAX_CONTENT)throw new IOException("WCP size exceeded");
                    Files.createDirectories(path.getParent());
                    try(OutputStream out=new BufferedOutputStream(Files.newOutputStream(path,StandardOpenOption.CREATE_NEW))){copy(in,out,size);}
                    if((mode&0111)!=0&&!path.toFile().setExecutable(true,true))throw new IOException("Cannot mark guest executable");
                }else throw new IOException("Unsupported tar entry");
                skip(in,(512-size%512)%512);
            }
            if(seen.size()!=2255||total!=EXPECTED_CONTENT||links.size()!=14)throw new IOException("WCP contents mismatch "+seen.size()+"/"+total+"/"+links.size());
            for(int b;(b=in.read())!=-1;)if(b!=0)throw new IOException("Unexpected trailer");
        }
        // Create only the fourteen exact relative aliases after regular file extraction.
        for(Map.Entry<Path,Path> link:links.entrySet())Files.createSymbolicLink(link.getKey(),link.getValue());
        for(Path link:links.keySet())if(!Files.isRegularFile(link)||!link.toRealPath().startsWith(root.toRealPath()))throw new IOException("Invalid alias target");
        for(String name:List.of("bin/wine","bin/wineserver","lib/wine/x86_64-unix/ntdll.so","profile.json","prefixPack.txz"))
            if(!Files.isRegularFile(root.resolve(name)))throw new IOException("Missing WCP entry");
    }
    public static void main(String[] args)throws Exception {
        try(InputStream in=Files.newInputStream(Path.of(args[0]))){WineArchive.verifyCopy(in,Path.of(args[1]),n->{},SIZE,SHA256);}
        extractVerified(Path.of(args[1]),Path.of(args[2]));
        System.out.println("BIONIC_WCP_IMPORT=PASS");
    }
}
