// SPDX-License-Identifier: GPL-3.0-only
package org.winecellar.app;

import java.nio.charset.StandardCharsets;
import java.nio.file.Path;

/** Runs the exact JNI transport on a host JVM; not an Android device test. */
public final class NativeCore {
    private native void nativeOpen(byte[] root);
    private native byte[] nativeCall(byte[] request);
    private static byte[] utf8(String s) { return s.getBytes(StandardCharsets.UTF_8); }
    private String call(String json) {
        return new String(nativeCall(utf8(json)), StandardCharsets.UTF_8);
    }
    private static void require(String reply, String substring) {
        if (!reply.contains(substring)) throw new AssertionError(reply);
    }
    public static void main(String[] args) {
        System.load(Path.of(args[0]).toAbsolutePath().toString());
        NativeCore core = new NativeCore();
        core.nativeOpen(utf8(args[1]));
        core.nativeOpen(utf8(args[1])); // reconnect to same application library
        require(core.call("{\"api_version\":1,\"id\":1,\"method\":\"hello\"}"), "\"platform\":\"android\"");
        require(core.call("{\"api_version\":1,\"id\":2,\"method\":\"create_environment\",\"params\":{\"name\":\"测试 🍷\",\"template\":\"gaming\"}}"), "\"status\":\"ok\"");
        require(core.call("{\"api_version\":1,\"id\":3,\"method\":\"list_environments\"}"), "测试 🍷");
        require(core.call("{\"api_version\":99,\"id\":4,\"method\":\"hello\"}"), "unsupported_api");
        try {
            core.nativeOpen(utf8(args[1] + "/different"));
            throw new AssertionError("Changed application library unexpectedly");
        } catch (IllegalStateException expected) {
            require(expected.getMessage(), "different library");
        }
        System.out.println("ANDROID_JNI_HOST_SMOKE_PASS");
    }
}
