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
public final class BionicWineActivity extends Activity {
    private TextView output; private Button download, pick, run;
    private final ProbeTranscript transcript = new ProbeTranscript();
    private static final int IMPORT=1, MAX_LOG=64*1024;
    private Path base, runner, prefix;
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        base=getFilesDir().toPath();runner=base.resolve("wb");prefix=base.resolve("pb");
        LinearLayout layout=new LinearLayout(this);layout.setOrientation(LinearLayout.VERTICAL);
        int pad=(int)(16*getResources().getDisplayMetrics().density);layout.setPadding(pad,pad,pad,pad);
        TextView title=new TextView(this);title.setText("Wine Cellar · Android Bionic Runner");title.setTextSize(22);layout.addView(title);
        TextView intro=new TextView(this);intro.setText("使用 GameNative 的 Android/Bionic Proton 11.0-3 x86-64（78 MB）。从官方发布源下载或手动选择 WCP；校验后装入独立目录，不影响原 Linux Runner。");layout.addView(intro);
        download=new Button(this);download.setText("下载 Android Bionic Runner 并测试（78 MB）");
        download.setOnClickListener(v->start(null,true));layout.addView(download);
        pick=new Button(this);pick.setText("选择 Android Bionic WCP");pick.setOnClickListener(v->{
            Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);i.setType("*/*");i.addCategory(Intent.CATEGORY_OPENABLE);
            startActivityForResult(i,IMPORT);
        });layout.addView(pick);
        run=new Button(this);run.setText("运行 Wine 测试");run.setEnabled(Files.isRegularFile(runner.resolve(".cellar-ready")));run.setOnClickListener(v->start(null,false));layout.addView(run);
        LinearLayout copies=new LinearLayout(this);copies.setOrientation(LinearLayout.HORIZONTAL);
        Button copy=new Button(this);copy.setText("复制简短结果");copy.setOnClickListener(v->getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Wine probe summary",transcript.summaryText())));copies.addView(copy,new LinearLayout.LayoutParams(0,ViewGroup.LayoutParams.WRAP_CONTENT,1f));
        Button full=new Button(this);full.setText("复制完整日志");full.setOnClickListener(v->getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Wine probe full log",transcript.detailText())));copies.addView(full,new LinearLayout.LayoutParams(0,ViewGroup.LayoutParams.WRAP_CONTENT,1f));layout.addView(copies);
        output=new TextView(this);output.setTextIsSelectable(true);output.setTypeface(Typeface.MONOSPACE);
        ScrollView scroll=new ScrollView(this);scroll.addView(output);layout.addView(scroll,new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,0,1f));setContentView(layout);
    }
    @Override public void onActivityResult(int req,int result,Intent data) {
        super.onActivityResult(req,result,data);if(req==IMPORT&&result==RESULT_OK&&data!=null&&data.getData()!=null) start(data.getData(),false);
    }
    private void append(String text) {transcript.append(text);runOnUiThread(()->{if(!isDestroyed())output.append(text);});}
    private void start(Uri uri,boolean online) {
        download.setEnabled(false);pick.setEnabled(false);run.setEnabled(false);
        String head="android_api="+Build.VERSION.SDK_INT+"\npackage_target="+getApplicationInfo().targetSdkVersion+"\n";
        transcript.reset(head);output.setText(head);
        new Thread(()->{
            try {
                if((online||uri!=null)&&!Files.isRegularFile(runner.resolve(".cellar-ready"))) importWine(uri,online);
                if(!Files.isRegularFile(runner.resolve(".cellar-ready"))) throw new IOException("Import Wine archive first");
                append("runner_ready=PASS\n");
                tests();
            }catch(Exception e){append("\nprobe_error="+e.getClass().getSimpleName()+": "+e.getMessage()+"\noverall=FAIL\n");}
            finally{runOnUiThread(()->{if(!isDestroyed()){download.setEnabled(true);pick.setEnabled(true);run.setEnabled(Files.isRegularFile(runner.resolve(".cellar-ready")));}});}
        },"wine-probe").start();
    }
    private void importWine(Uri uri,boolean online) throws Exception {
        if(Files.exists(runner))throw new IOException("Runner staging conflict");
        Path temp=Files.createTempDirectory(base,"stage-");
        Path archive=temp.resolve("runner.tar.xz"), dest=temp.resolve("runner");
        try {
            if(online) {
                append("Downloading pinned GameNative Bionic Proton 11.0-3…\n");
                WineDownload.fetchBionic(archive,n->append("download="+(n*100/WcpArchive.SIZE)+"%\n"));
            } else {
                append("Verifying archive SHA-256…\n");
                try(InputStream in=getContentResolver().openInputStream(uri)) {if(in==null)throw new IOException("Cannot open selected archive");WineArchive.verifyCopy(in,archive,n->{},WcpArchive.SIZE,WcpArchive.SHA256);}
            }
            append("archive_sha256=PASS\nExtracting verified Wine…\n");
            Files.createDirectory(dest);WcpArchive.extractVerified(archive,dest);
            Files.writeString(dest.resolve(".cellar-ready"),WcpArchive.SHA256,StandardOpenOption.CREATE_NEW);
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
        env.put("BOX64_LD_LIBRARY_PATH",runner.resolve("lib/wine/x86_64-unix").toString());
        env.put("BOX64_DYNAREC","1");env.put("BOX64_DYNACACHE","0");env.put("BOX64_LOG","1");env.put("BOX64_NORCFILES","1");
        env.put("WINEPREFIX",prefix.toString());env.put("WINELOADER",runner.resolve("bin/wine").toString());
        env.put("WINESERVER",runner.resolve("bin/wineserver").toString());
        env.put("WINEDLLOVERRIDES","mscoree,mshtml=");env.put("WINEESYNC","0");env.put("WINEFSYNC","0");
        env.put("WINEDEBUG","fixme-all,warn-all,err+all");
        env.put("LC_ALL","C.UTF-8");
        env.put("PROTON_NO_NTSYNC","1");
        env.put("PREFIX",runner.toString());
        transcript.detail("\n== "+label+" ==\n");append("running="+label+"\n");Process p=pb.start();p.getOutputStream().close();
        LimitedLog log=new LimitedLog();Thread drain=new Thread(()->{
            try(InputStream in=p.getInputStream()){byte[] b=new byte[4096];for(int n;(n=in.read(b))!=-1;)log.add(b,n);}catch(IOException ignored){}
        },"wine-log");drain.start();
        boolean exited=false;
        try{exited=p.waitFor(timeout,TimeUnit.SECONDS);if(!exited){p.destroyForcibly();p.waitFor(3,TimeUnit.SECONDS);}}
        finally{if(p.isAlive())p.destroyForcibly();}
        drain.join(2000);if(drain.isAlive()){p.getInputStream().close();drain.join(1000);}
        String captured=log.text();int code=exited?p.exitValue():-1;transcript.detail(captured+"\nexit_code="+code+(exited?"":" (timeout)")+"\n");
        return new Result(exited,code,captured);
    }
    private static final class LimitedLog {
        private final byte[] b=new byte[MAX_LOG];private int used,next;private long total;
        synchronized void add(byte[] buf,int n){for(int i=0;i<n;i++){b[next]=buf[i];next=(next+1)%b.length;used=Math.min(used+1,b.length);total++;}}
        synchronized String text(){byte[] out=new byte[used];int start=(next-used+b.length)%b.length;for(int i=0;i<used;i++)out[i]=b[(start+i)%b.length];
            return (total>used?"[tail of truncated log]\n":"")+new String(out,StandardCharsets.UTF_8);}
    }
    private boolean report(String name,Result r,String marker) {
        boolean ok=ProbeTranscript.passed(r.exited,r.code,r.log,marker);
        append(ProbeTranscript.result(name,r.exited,r.code,r.log,marker));return ok;
    }
    private void tests() throws Exception {
        Files.createDirectories(base.resolve("h"));Files.createDirectories(base.resolve("t"));Files.createDirectories(base.resolve("l"));

        asset("pe64.exe",base.resolve("pe64.exe"),false);asset("pe32.exe",base.resolve("pe32.exe"),false);
        // The Android runner is not a Linux/glibc runner. Do not inject glibc libraries.
        append("provider=gamenative-proton-11.0-3-bionic-x86_64\n");
        // Explicitly verify actual ELF programs, then run the console-only Windows workload.
        boolean wine=report("wine_version",guest("Bionic Wine version","wine",30,"--version"),"wine-11.0");
        boolean server=report("wineserver_version",guest("Bionic Wineserver version","wineserver",30,"--version"),"Wine 11.0");
        if(!wine||!server){append("wineboot=SKIPPED\nwine_pe64=SKIPPED\nwine_pe32=SKIPPED\noverall=FAIL\n");return;}
        boolean all=false;
        try{
            Result boot=guest("wineboot init","wine",120,"wineboot","-i");
            boolean bootExit=report("wineboot",boot,null);
            boolean registry=Files.isRegularFile(prefix.resolve("system.reg"));
            append("prefix_registry="+(registry?"PRESENT":"ABSENT")+"\n");
            if(!bootExit||!registry){append("wine_pe64=SKIPPED\nwine_pe32=SKIPPED\n");return;}
            boolean pe64=report("wine_pe64",guest("PE32+ x86-64 console","wine",45,base.resolve("pe64.exe").toString()),"CELLAR_WINE_PE64=PASS");
            boolean pe32=report("wine_pe32",guest("PE32 i386 console","wine",45,base.resolve("pe32.exe").toString()),"CELLAR_WINE_PE32=PASS");
            all=pe64&&pe32;
        }finally{
            // The only server addressed is the probe's own exact private prefix.
            boolean cleanup=report("wineserver_cleanup",guest("Stop private wineserver","wineserver",10,"-k"),null);
            append("overall="+(all&&cleanup?"PASS":"FAIL")+"\n");
        }
    }
}
