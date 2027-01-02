// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;

import java.io.*;
import java.nio.file.*;
import java.util.UUID;

/** Copies a user-selected document once, then validates and publishes it. */
final class GuestProgramImport {
    static String safeName(String display){
        String name=display==null?"program.exe":display;
        name=name.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]","_").trim();
        if(name.length()>116){
            int end=116;
            if(Character.isHighSurrogate(name.charAt(end-1)))end--;
            name=name.substring(0,end);
        }
        while(name.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>180){
            name=name.substring(0,name.offsetByCodePoints(0,name.codePointCount(0,name.length())-1));
        }
        if(name.isEmpty()||name.equals(".")||name.equals(".."))name="program";
        if(!name.toLowerCase(java.util.Locale.ROOT).endsWith(".exe"))name+=".exe";
        return name;
    }
    static File copy(File imports,String display,InputStream input)throws IOException{
        // Only new per-import directory is touched; do not overwrite earlier apps.
        Files.createDirectories(imports.toPath());
        Path dir=Files.createDirectory(imports.toPath().resolve(UUID.randomUUID().toString()));
        Path partial=dir.resolve(".partial");
        Path target=dir.resolve(safeName(display));
        boolean published=false;
        try{
            long total=0;
            try(InputStream in=input;FileOutputStream out=new FileOutputStream(partial.toFile())){
                byte[] buf=new byte[65536];
                for(int n;(n=in.read(buf))!=-1;){
                    total+=n;
                    if(total>PeExecutable.MAX_BYTES)throw new IOException("EXE exceeds 512 MiB");
                    out.write(buf,0,n);
                }
                out.getFD().sync();
            }
            PeExecutable.read(partial.toFile());
            Files.move(partial,target,StandardCopyOption.ATOMIC_MOVE);
            published=true;return target.toFile();
        }finally{
            if(!published){Files.deleteIfExists(partial);Files.deleteIfExists(dir);}
        }
    }
}
