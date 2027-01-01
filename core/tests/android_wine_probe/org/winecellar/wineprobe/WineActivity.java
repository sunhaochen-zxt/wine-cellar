// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.wineprobe;

import android.app.Activity;
import android.content.*;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.graphics.Typeface;
import android.widget.*;
import android.view.ViewGroup;
import java.io.*;
import java.nio.file.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.TimeUnit;

/** Fixed diagnostic; never accepts executable paths or unverified Wine archives. */
public final class WineActivity extends Activity {
    private TextView output; private Button download, pick, run;
    private static final int IMPORT=1, MAX_LOG=64*1024;
    private Path base, runner, prefix;
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        base=getFilesDir().toPath();runner=base.resolve("w");prefix=base.resolve("p");
        LinearLayout layout=new LinearLayout(this);layout.setOrientation(LinearLayout.VERTICAL);
        int pad=(int)(16*getResources().getDisplayMetrics().density);layout.setPadding(pad,pad,pad,pad);
        TextView title=new TextView(this);title.setText("Wine Cellar · Wine probe");title.setTextSize(22);layout.addView(title);
        TextView intro=new TextView(this);intro.setText("一键从官方发布源下载 Wine 10.0 WoW64（65 MB），或选择原始压缩包。校验完整 SHA-256 后导入私有空间（约 700 MB，另需前缀空间）。只测试控制台，不需要 root。");layout.addView(intro);
        download=new Button(this);download.setText("下载 Wine 10.0 并测试（65 MB）");
        download.setOnClickListener(v->start(null,true));layout.addView(download);
        pick=new Button(this);pick.setText("选择 Wine 10.0 压缩包");pick.setOnClickListener(v->{
            Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);i.setType("*/*");i.addCategory(Intent.CATEGORY_OPENABLE);
            startActivityForResult(i,IMPORT);
        });layout.addView(pick);
        run=new Button(this);run.setText("运行 Wine 测试");run.setEnabled(Files.isRegularFile(runner.resolve(".cellar-ready")));run.setOnClickListener(v->start(null,false));layout.addView(run);
        Button copy=new Button(this);copy.setText("复制结果");copy.setOnClickListener(v->getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Wine probe",output.getText())));layout.addView(copy);
        output=new TextView(this);output.setTextIsSelectable(true);output.setTypeface(Typeface.MONOSPACE);
        ScrollView scroll=new ScrollView(this);scroll.addView(output);layout.addView(scroll,new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,0,1f));setContentView(layout);
    }
    @Override public void onActivityResult(int req,int result,Intent data) {
        super.onActivityResult(req,result,data);if(req==IMPORT&&result==RESULT_OK&&data!=null&&data.getData()!=null) start(data.getData(),false);
    }
    private void append(String text) {runOnUiThread(()->{if(!isDestroyed())output.append(text);});}
    private void start(Uri uri,boolean online) {
        download.setEnabled(false);pick.setEnabled(false);run.setEnabled(false);output.setText("android_api="+Build.VERSION.SDK_INT+"\npackage_target="+getApplicationInfo().targetSdkVersion+"\n");
        new Thread(()->{
            try {
                if((online||uri!=null)&&!Files.isRegularFile(runner.resolve(".cellar-ready"))) importWine(uri,online);
                if(!Files.isRegularFile(runner.resolve(".cellar-ready"))) throw new IOException("Import Wine archive first");
                tests();
            }catch(Exception e){append("\nprobe_error="+e.getClass().getSimpleName()+": "+e.getMessage()+"\n");}
            finally{runOnUiThread(()->{if(!isDestroyed()){download.setEnabled(true);pick.setEnabled(true);run.setEnabled(Files.isRegularFile(runner.resolve(".cellar-ready")));}});}
        },"wine-probe").start();
    }
    private void importWine(Uri uri,boolean online) throws Exception {
        if(Files.exists(runner))throw new IOException("Runner staging conflict");
        Path temp=Files.createTempDirectory(base,"stage-");
        Path archive=temp.resolve("runner.tar.xz"), dest=temp.resolve("runner");
        try {
            if(online) {
                append("Downloading pinned official Wine 10.0 release…\n");
                WineDownload.fetch(archive,n->append("download="+(n*100/WineArchive.ARCHIVE_SIZE)+"%\n"));
            } else {
                append("Verifying archive SHA-256…\n");
                try(InputStream in=getContentResolver().openInputStream(uri)) {if(in==null)throw new IOException("Cannot open selected archive");WineArchive.verifyCopy(in,archive);}
            }
            append("archive_sha256=PASS\nExtracting verified Wine…\n");
            Files.createDirectory(dest);WineArchive.extractVerified(archive,dest);
            // Replace only the two version-matched source-built components in the disposable imported copy.
            asset("wineserver",dest.resolve("bin/wineserver"),true);
            asset("ntdll.so",dest.resolve("lib/wine/x86_64-unix/ntdll.so"),false);
            Files.writeString(dest.resolve(".cellar-ready"),WineArchive.SHA256,StandardOpenOption.CREATE_NEW);
            Files.move(dest,runner,StandardCopyOption.ATOMIC_MOVE);append("wine_import=PASS\n");
        }finally{
            // No following of symbolic links, only this freshly created staging directory.
            try(java.util.stream.Stream<Path> s=Files.walk(temp)){for(Path p:s.sorted(Comparator.reverseOrder()).toArray(Path[]::new))Files.deleteIfExists(p);}
        }
    }
    private void asset(String name,Path dest,boolean exec) throws IOException {
        try(InputStream in=getAssets().open(name)){Files.copy(in,dest,StandardCopyOption.REPLACE_EXISTING);}
        if(exec&&!dest.toFile().setExecutable(true,true))throw new IOException("Cannot mark guest executable");
    }
    private static final class Result {
        final boolean exited; final int code; final String log;
        Result(boolean e,int c,String l){exited=e;code=c;log=l;}
    }
    private Result guest(String label,String binary,int timeout,String...args) throws Exception {
        List<String> command=new ArrayList<>();
        command.add(new File(getApplicationInfo().nativeLibraryDir,"libcellar_box64.so").getAbsolutePath());
        command.add(Path.of(binary).isAbsolute()?binary:runner.resolve("bin").resolve(binary).toString());Collections.addAll(command,args);
        ProcessBuilder pb=new ProcessBuilder(command);pb.directory(base.toFile());pb.redirectErrorStream(true);
        Map<String,String> env=pb.environment();env.remove("LD_PRELOAD");env.remove("LD_LIBRARY_PATH");env.remove("DISPLAY");env.remove("WAYLAND_DISPLAY");
        env.put("HOME",base.resolve("h").toString());env.put("TMPDIR",base.resolve("t").toString());
        env.put("PATH",runner.resolve("bin")+":"+env.getOrDefault("PATH","/system/bin"));
        env.put("BOX64_PATH",runner.resolve("bin").toString());
        env.put("BOX64_LD_LIBRARY_PATH",base.resolve("l")+":"+runner.resolve("lib/wine/x86_64-unix"));
        env.put("BOX64_DYNAREC","1");env.put("BOX64_DYNACACHE","0");env.put("BOX64_LOG","1");env.put("BOX64_NORCFILES","1");
        env.put("WINEPREFIX",prefix.toString());env.put("WINELOADER",runner.resolve("bin/wine").toString());
        env.put("WINESERVER",runner.resolve("bin/wineserver").toString());
        env.put("WINEDLLOVERRIDES","mscoree,mshtml=");env.put("WINEESYNC","0");env.put("WINEFSYNC","0");
        env.put("WINEDEBUG","fixme-all,warn-all,err+all");
        env.put("LC_ALL","C");
        append("\n== "+label+" ==\n");Process p=pb.start();p.getOutputStream().close();
        LimitedLog log=new LimitedLog();Thread drain=new Thread(()->{
            try(InputStream in=p.getInputStream()){byte[] b=new byte[4096];for(int n;(n=in.read(b))!=-1;)log.add(b,n);}catch(IOException ignored){}
        },"wine-log");drain.start();
        boolean exited=false;
        try{exited=p.waitFor(timeout,TimeUnit.SECONDS);if(!exited){p.destroyForcibly();p.waitFor(3,TimeUnit.SECONDS);}}
        finally{if(p.isAlive())p.destroyForcibly();}
        drain.join(2000);if(drain.isAlive()){p.getInputStream().close();drain.join(1000);}
        String captured=log.text();int code=exited?p.exitValue():-1;append(captured+"\nexit_code="+code+(exited?"":" (timeout)")+"\n");
        return new Result(exited,code,captured);
    }
    private static final class LimitedLog {
        private final byte[] b=new byte[MAX_LOG];private int used,next;private long total;
        synchronized void add(byte[] buf,int n){for(int i=0;i<n;i++){b[next]=buf[i];next=(next+1)%b.length;used=Math.min(used+1,b.length);total++;}}
        synchronized String text(){byte[] out=new byte[used];int start=(next-used+b.length)%b.length;for(int i=0;i<used;i++)out[i]=b[(start+i)%b.length];
            return (total>used?"[tail of truncated log]\n":"")+new String(out,StandardCharsets.UTF_8);}
    }
    private boolean report(String name,Result r,String marker) {
        boolean ok=r.exited&&r.code==0&&(marker==null||r.log.contains(marker));append(name+"="+(ok?"PASS":"FAIL")+"\n");return ok;
    }
    private void tests() throws Exception {
        Files.createDirectories(base.resolve("h"));Files.createDirectories(base.resolve("t"));Files.createDirectories(base.resolve("l"));
        asset("libgcc_s.so.1",base.resolve("l/libgcc_s.so.1"),false);
        asset("pe64.exe",base.resolve("pe64.exe"),false);asset("pe32.exe",base.resolve("pe32.exe"),false);
        asset("guest_glibc_abi",base.resolve("guest_glibc_abi"),true);
        report("glibc_abi",guest("Android glibc ABI",base.resolve("guest_glibc_abi").toString(),30),"CELLAR_GLIBC_ABI=PASS");
        // Explicitly verify actual ELF programs, then run the console-only Windows workload.
        boolean wine=report("wine_version",guest("Wine version","wine",30,"--version"),"wine-10.0");
        boolean server=report("wineserver_version",guest("Wineserver version","wineserver",30,"--version"),"Wine 10.0");
        if(!wine||!server){append("wineboot=SKIPPED\n");return;}
        try{
            Result boot=guest("wineboot init","wine",120,"wineboot","-i");
            boolean booted=report("wineboot",boot,null)&&Files.isRegularFile(prefix.resolve("system.reg"));
            append("prefix_registry="+(Files.isRegularFile(prefix.resolve("system.reg"))?"PRESENT":"ABSENT")+"\n");
            if(!booted){append("PE tests skipped; prefix did not initialize.\n");return;}
            report("wine_pe64",guest("PE32+ x86-64 console","wine",45,base.resolve("pe64.exe").toString()),"CELLAR_WINE_PE64=PASS");
            report("wine_pe32",guest("PE32 i386 console","wine",45,base.resolve("pe32.exe").toString()),"CELLAR_WINE_PE32=PASS");
        }finally{
            // The only server addressed is the probe's own exact private prefix.
            report("wineserver_cleanup",guest("Stop private wineserver","wineserver",10,"-k"),null);
        }
    }
}
