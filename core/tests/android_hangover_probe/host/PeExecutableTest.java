// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.hangoverprobe;
import java.io.*;
import java.nio.file.*;
import java.util.*;

public final class PeExecutableTest {
    private static void reject(File f)throws Exception{
        try{PeExecutable.read(f);throw new AssertionError("accepted bad image");}
        catch(IOException expected){}
    }
    private static int pe(byte[] bytes){return (bytes[60]&255)|((bytes[61]&255)<<8)|((bytes[62]&255)<<16)|((bytes[63]&255)<<24);}
    public static void main(String[] args)throws Exception{
        File x64=new File(args[0]),x86=new File(args[1]);
        if(!PeExecutable.read(x64).machine.equals("x64")||!PeExecutable.read(x86).machine.equals("x86")||
                !PeExecutable.read(x64).graphical||!PeExecutable.read(x86).graphical)throw new AssertionError("real PEs");
        Path root=Files.createTempDirectory("pe-test");
        try{
            byte[] raw=Files.readAllBytes(x64.toPath());int offset=pe(raw);
            Path bad=root.resolve("bad.exe");
            Files.write(bad,new byte[]{1,2});reject(bad.toFile());
            byte[] invalid=raw.clone();Arrays.fill(invalid,60,64,(byte)0xff);Files.write(bad,invalid);reject(bad.toFile());
            invalid=raw.clone();invalid[offset+23]|=0x20;Files.write(bad,invalid);reject(bad.toFile()); // DLL
            invalid=raw.clone();invalid[offset+4]=0;invalid[offset+5]=0;Files.write(bad,invalid);reject(bad.toFile());
            invalid=raw.clone();invalid[offset+24+68]=1;invalid[offset+24+69]=0;Files.write(bad,invalid);reject(bad.toFile());
            Files.write(bad,Arrays.copyOf(raw,128));reject(bad.toFile());
            File imports=root.resolve("imports").toFile();
            File a=GuestProgramImport.copy(imports,"../../测试.exe",new ByteArrayInputStream(raw));
            File b=GuestProgramImport.copy(imports,"../../测试.exe",new ByteArrayInputStream(raw));
            if(a.equals(b)||!a.getCanonicalFile().toPath().startsWith(imports.getCanonicalFile().toPath())||
                    !a.getName().equals(".._.._测试.exe")||!Arrays.equals(raw,Files.readAllBytes(a.toPath())))
                throw new AssertionError("safe copy");
            int count=imports.list().length;
            try{GuestProgramImport.copy(imports,"invalid.exe",new ByteArrayInputStream(new byte[]{1,2}));throw new AssertionError("invalid import");}
            catch(IOException expected){}
            if(imports.list().length!=count)throw new AssertionError("partial import left");
            String longName=GuestProgramImport.safeName(String.join("",Collections.nCopies(116,"🍷")));
            if(longName.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>184||!longName.endsWith(".exe"))throw new AssertionError("long name");
            System.out.println("PE_GUI_IMPORT=PASS real-x86 real-x64 malformed offset DLL arch subsystem truncation traversal duplicate cleanup UTF8-name");
        }finally{
            try(java.util.stream.Stream<Path> paths=Files.walk(root)){
                for(Path p:(Iterable<Path>)paths.sorted(Comparator.reverseOrder())::iterator)Files.delete(p);
            }
        }
    }
}
