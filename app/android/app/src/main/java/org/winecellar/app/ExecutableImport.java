// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import android.content.ContentResolver;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import java.io.*;
import java.nio.file.*;
import java.util.Locale;
import java.util.UUID;

/** Copy a user-selected executable into application-owned storage; never execute it here. */
final class ExecutableImport {
    private static final long LIMIT=1024L*1024*1024;
    private ExecutableImport(){}
    static Path importExe(ContentResolver resolver, Uri uri, Path root)throws Exception {
        String name="program.exe";
        try(Cursor c=resolver.query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
            if(c!=null&&c.moveToFirst()&&!c.isNull(0))name=c.getString(0);
        }
        name=name.replaceAll("[\\\\/\\p{Cntrl}]","_");
        if(name.length()>120||!name.toLowerCase(Locale.ROOT).endsWith(".exe")||name.equals(".exe"))name="program.exe";
        Path imports=root.resolve("program-imports");Files.createDirectories(imports);
        if(Files.isSymbolicLink(imports))throw new IOException("Unsafe program import directory");
        Path folder=Files.createDirectory(imports.resolve(UUID.randomUUID().toString()));
        Path dest=folder.resolve(name);
        boolean ok=false;
        try(InputStream in=resolver.openInputStream(uri)){
            if(in==null)throw new IOException("Cannot read selected file");
            int a=in.read(),b=in.read();if(a!='M'||b!='Z')throw new IOException("Not a Windows EXE");
            try(OutputStream out=Files.newOutputStream(dest,StandardOpenOption.CREATE_NEW)){
                out.write(a);out.write(b);long count=2;byte[] buf=new byte[65536];
                for(int n;(n=in.read(buf))!=-1;){count+=n;if(count>LIMIT)throw new IOException("Executable exceeds 1 GiB");out.write(buf,0,n);}
            }
            ok=true;return dest;
        }finally{if(!ok){Files.deleteIfExists(dest);Files.deleteIfExists(folder);}}
    }
}
