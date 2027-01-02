// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;

import java.io.*;
import java.nio.file.Files;
import java.nio.file.LinkOption;

/** Bounded PE/COFF identification, not an assertion of Wine compatibility. */
final class PeExecutable {
    static final long MAX_BYTES=512L*1024*1024;
    final String machine;
    final boolean graphical;
    private PeExecutable(String machine,boolean graphical){this.machine=machine;this.graphical=graphical;}
    private static int u16(RandomAccessFile f)throws IOException{return f.readUnsignedByte()|(f.readUnsignedByte()<<8);}
    private static long u32(RandomAccessFile f)throws IOException{return (long)u16(f)|((long)u16(f)<<16);}
    static PeExecutable read(File file)throws IOException{
        if(!Files.isRegularFile(file.toPath(),LinkOption.NOFOLLOW_LINKS))throw new IOException("Not a regular EXE file");
        try(RandomAccessFile f=new RandomAccessFile(file,"r")){
            long size=f.length();
            if(size<128||size>MAX_BYTES)throw new IOException("Invalid EXE length");
            if(u16(f)!=0x5a4d)throw new IOException("Missing MZ header");
            f.seek(0x3c);long pe=u32(f);
            if(pe<64||pe>size-24)throw new IOException("Invalid PE header offset");
            f.seek(pe);if(u32(f)!=0x4550)throw new IOException("Missing PE signature");
            int machine=u16(f),sections=u16(f);
            f.seek(pe+20);int optSize=u16(f),flags=u16(f);
            if((flags&2)==0||(flags&0x2000)!=0)throw new IOException("Not an executable image (DLL or object)");
            if(sections<1||sections>96||optSize<70||pe+24L+optSize+40L*sections>size)throw new IOException("Invalid PE section table");
            int magic=u16(f);String name;
            if(machine==0x14c&&magic==0x10b)name="x86";
            else if(machine==0x8664&&magic==0x20b)name="x64";
            else if(machine==0xaa64&&magic==0x20b)name="arm64";
            else throw new IOException("Unsupported PE machine/format: 0x"+Integer.toHexString(machine));
            f.seek(pe+24+68);int subsystem=u16(f);
            if(subsystem!=2&&subsystem!=3)throw new IOException("Unsupported Windows subsystem: "+subsystem);
            return new PeExecutable(name,subsystem==2);
        }
    }
}
