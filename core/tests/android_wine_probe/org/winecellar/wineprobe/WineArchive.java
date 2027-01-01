// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

import java.io.*;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import java.util.function.LongConsumer;
import org.tukaani.xz.XZInputStream;

/** A deliberately fixed diagnostic importer, not a general-purpose tar extractor. */
public final class WineArchive {
    public static final String SHA256 = "aeebbbf239e548f0136f1cd72a2e109dd9a572a8f703da3c09fa40d74d5c255f";
    public static final long ARCHIVE_SIZE=65074156L;
    private static final long MAX_UNPACKED=700000000L;
    private static final String ROOT="wine-10.0-amd64-wow64";
    private static final Set<String> SKIP_LINKS=Set.of(ROOT+"/bin/winecpp",ROOT+"/bin/wineg++");
    private WineArchive() {}
    private static String field(byte[] b,int off,int len) {
        int end=off; while(end<off+len && b[end]!=0) end++;
        return new String(b,off,end-off,java.nio.charset.StandardCharsets.UTF_8);
    }
    private static long octal(byte[] b,int off,int len) throws IOException {
        try { return Long.parseLong(field(b,off,len).trim(),8); }
        catch(NumberFormatException e) { throw new IOException("Invalid tar number",e); }
    }
    private static void readFully(InputStream in,byte[] bytes) throws IOException {
        int p=0; while(p<bytes.length) { int n=in.read(bytes,p,bytes.length-p); if(n<0) throw new EOFException(); p+=n; }
    }
    private static void skipFully(InputStream in,long size) throws IOException {
        while(size>0) { long n=in.skip(size); if(n<=0) {if(in.read()<0)throw new EOFException();n=1;} size-=n; }
    }
    private static void copyN(InputStream in,OutputStream out,long size) throws IOException {
        byte[] b=new byte[65536];
        while(size>0) { int n=in.read(b,0,(int)Math.min(size,b.length)); if(n<0)throw new EOFException(); out.write(b,0,n);size-=n; }
    }
    public static void verifyCopy(InputStream source,Path archive) throws Exception {
        verifyCopy(source,archive,n->{});
    }
    public static void verifyCopy(InputStream source,Path archive,LongConsumer progress) throws Exception {
        verifyCopy(source,archive,progress,ARCHIVE_SIZE,SHA256);
    }
    static void verifyCopy(InputStream source,Path archive,LongConsumer progress,long expectedSize,String expectedSha) throws Exception {
        MessageDigest sha=MessageDigest.getInstance("SHA-256");long total=0, next=0;
        try(OutputStream out=Files.newOutputStream(archive,StandardOpenOption.CREATE_NEW)) {
            byte[] b=new byte[65536];for(int n;(n=source.read(b))!=-1;) {
                total+=n;if(total>expectedSize)throw new IOException("Unexpected archive size");
                sha.update(b,0,n);out.write(b,0,n);
                if(total>=next) {progress.accept(total);next=total+expectedSize/10;}
            }
        }
        StringBuilder digest=new StringBuilder();for(byte b:sha.digest())digest.append(String.format(Locale.ROOT,"%02x",b&255));
        if(total!=expectedSize || !expectedSha.equals(digest.toString()))throw new IOException("Wine archive SHA-256 mismatch");
        progress.accept(total);
    }
    /** Caller must first verifyCopy; target must be a freshly created private directory. */
    public static void extractVerified(Path archive,Path target) throws IOException {
        if(!Files.isDirectory(target) || Files.isSymbolicLink(target))throw new IOException("Invalid staging directory");
        Path root=target.toAbsolutePath().normalize();
        Set<String> seen=new HashSet<>();long total=0;int entries=0;String longName=null;
        try(InputStream in=new BufferedInputStream(new XZInputStream(new BufferedInputStream(Files.newInputStream(archive)),128*1024))) {
            byte[] h=new byte[512];
            for(;;) {
                readFully(in,h);boolean zero=true;for(byte b:h)if(b!=0){zero=false;break;}
                if(zero) { readFully(in,h); for(byte b:h)if(b!=0)throw new IOException("Invalid tar trailer"); break; }
                long sum=0;for(int i=0;i<h.length;i++)sum+=i>=148&&i<156?32:(h[i]&255);
                if(sum!=octal(h,148,8))throw new IOException("Tar checksum mismatch");
                long size=octal(h,124,12), mode=octal(h,100,8);
                if(size<0 || size>MAX_UNPACKED)throw new IOException("Invalid tar entry size");
                int type=h[156]&255;
                if(type=='L') {
                    if(longName!=null || size==0 || size>1024)throw new IOException("Invalid GNU long name");
                    byte[] b=new byte[(int)size];readFully(in,b);longName=field(b,0,b.length);
                } else {
                    String name=longName!=null?longName:field(h,0,100); longName=null;
                    while(name.endsWith("/"))name=name.substring(0,name.length()-1);
                    if(!name.equals(ROOT)&&!name.startsWith(ROOT+"/"))throw new IOException("Unexpected root");
                    String rel=name.equals(ROOT)?"":name.substring(ROOT.length()+1);
                    if(rel.contains("\\")||rel.contains("\u0000")||rel.startsWith("/")||Arrays.asList(rel.split("/")).contains("..")||Arrays.asList(rel.split("/")).contains("."))throw new IOException("Unsafe tar path");
                    Path dest=root.resolve(rel).normalize();
                    if(!dest.startsWith(root)||!seen.add(rel)||++entries>3000)throw new IOException("Invalid duplicate or excess entry");
                    if(type=='5') {if(size!=0)throw new IOException("Directory payload");Files.createDirectories(dest);}
                    else if(type=='2') {
                        if(size!=0||!SKIP_LINKS.contains(name)||!"winegcc".equals(field(h,157,100)))throw new IOException("Unexpected symbolic link");
                        // The two omitted entries are build-time compiler aliases, never used by the diagnostic.
                    } else if(type=='0'||type==0) {
                        total+=size;if(total>MAX_UNPACKED||rel.isEmpty())throw new IOException("Archive too large");
                        Files.createDirectories(dest.getParent());
                        try(OutputStream out=new BufferedOutputStream(Files.newOutputStream(dest,StandardOpenOption.CREATE_NEW))) {copyN(in,out,size);}
                        if((mode&0111)!=0&&!dest.toFile().setExecutable(true,true))throw new IOException("Cannot mark guest file");
                    } else throw new IOException("Unsupported tar entry type "+type);
                }
                skipFully(in,(512-size%512)%512);
            }
            if(longName!=null||entries!=2719||total!=670527873L)throw new IOException("Unexpected Wine contents: "+entries+"/"+total);
            // Read compressed trailer to force integrity checking in XZInputStream.
            for(int b;(b=in.read())!=-1;)if(b!=0)throw new IOException("Unexpected tar trailer");
        }
        for(String rel:List.of("bin/wine","bin/wineserver","lib/wine/x86_64-unix/ntdll.so","lib/wine/i386-windows/ntdll.dll"))
            if(!Files.isRegularFile(root.resolve(rel)))throw new IOException("Incomplete Wine runner");
    }
    public static void main(String[] args) throws Exception {
        try(InputStream in=Files.newInputStream(Path.of(args[0]))) {verifyCopy(in,Path.of(args[1]));}
        extractVerified(Path.of(args[1]),Path.of(args[2]));
        System.out.println("WINE_ARCHIVE_IMPORT=PASS");
    }
}
