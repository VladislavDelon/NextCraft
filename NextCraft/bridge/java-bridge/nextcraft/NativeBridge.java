package nextcraft;

import java.nio.ByteBuffer;
import java.util.concurrent.atomic.AtomicBoolean;

public final class NativeBridge {
    private static final AtomicBoolean LOADED = new AtomicBoolean();

    private NativeBridge() {
    }

    public static synchronized void load(String absolutePath) {
        if (LOADED.get()) {
            return;
        }
        try {
            System.load(absolutePath);
            LOADED.set(true);
        } catch (Throwable throwable) {
            LOADED.set(false);
            throw throwable;
        }
    }

    public static boolean isLoaded() {
        return LOADED.get();
    }

    public static int processChunk(ByteBuffer buffer) {
        return Bridge.processChunk(buffer);
    }

    public static int submitChunkTask(long taskId, ByteBuffer buffer) {
        return Bridge.submitChunkTask(taskId, buffer);
    }

    public static int pollChunkResults(ByteBuffer out) {
        return Bridge.pollChunkResults(out);
    }

    public static int pendingChunkTasks() {
        return Bridge.pendingChunkTasks();
    }

    public static int sumBuffer(ByteBuffer buffer) {
        return Bridge.sumBuffer(buffer);
    }
}
