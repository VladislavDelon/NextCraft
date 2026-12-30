package nextcraft;

import java.nio.ByteBuffer;

public final class Bridge {
    static native int processChunk(ByteBuffer buffer);
    static native int submitChunkTask(long taskId, ByteBuffer buffer);
    static native int pollChunkResults(ByteBuffer out);
    static native int pendingChunkTasks();
    static native int sumBuffer(ByteBuffer buffer);

    private Bridge() {
    }

    private static void expect(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }

    private static void expectThrows(Class<? extends Throwable> type, Runnable runnable, String message) {
        try {
            runnable.run();
        } catch (Throwable throwable) {
            if (type.isInstance(throwable)) {
                return;
            }
            throw new AssertionError(message + ": wrong exception " + throwable);
        }
        throw new AssertionError(message + ": no exception");
    }

    private static int[] patternIndices() {
        int[] indices = new int[ChunkFormat.BLOCKS];
        for (int i = 0; i < indices.length; i++) {
            indices[i] = switch (i % 4) {
                case 0 -> 0;
                case 1 -> 1;
                case 2 -> 2;
                default -> 1;
            };
        }
        return indices;
    }

    private static int patternSolid() {
        return ChunkFormat.BLOCKS - ChunkFormat.BLOCKS / 4;
    }

    private static void testSyncChunk(BufferPool pool) {
        int[] palette = {0, 1, 2};
        ByteBuffer chunk = pool.acquire(ChunkFormat.totalSize(palette.length));
        ChunkFormat.encodeInto(chunk, palette, patternIndices(), 7, -3);
        int solid = processChunk(chunk);
        expect(solid == patternSolid(), "solid=" + solid);
        expect(ChunkFormat.paletteId(chunk, 1) == 2, "palette id 1 was not replaced");
        expect(ChunkFormat.paletteId(chunk, 2) == 2, "palette id 2 changed unexpectedly");
        expect(ChunkFormat.indexAt(chunk, 1) == 1, "packed index changed");
        pool.release(chunk);
    }

    private static void testInvalidSync(BufferPool pool) {
        int[] indices = new int[ChunkFormat.BLOCKS];
        expectThrows(
                IllegalArgumentException.class,
                () -> processChunk(ByteBuffer.allocate(ChunkFormat.totalSize(2))),
                "heap buffer accepted");

        ByteBuffer badMagic = pool.acquire(ChunkFormat.totalSize(2));
        ChunkFormat.encodeInto(badMagic, new int[] {0, 1}, indices, 0, 0);
        badMagic.putInt(0, 0);
        expectThrows(IllegalArgumentException.class, () -> processChunk(badMagic), "bad magic accepted");
        pool.release(badMagic);

        int[] palette = {0, 1, 2};
        int[] badIndices = patternIndices();
        badIndices[10] = 3;
        ByteBuffer badIndex = pool.acquire(ChunkFormat.totalSize(palette.length));
        ChunkFormat.encodeInto(badIndex, palette, badIndices, 0, 0);
        expectThrows(IllegalArgumentException.class, () -> processChunk(badIndex), "bad palette index accepted");
        pool.release(badIndex);

        expectThrows(IllegalArgumentException.class, () -> sumBuffer(ByteBuffer.allocate(16)), "heap sum accepted");
    }

    private static long[] pollOne(BufferPool pool, int attempts) throws InterruptedException {
        ByteBuffer results = pool.acquire(64);
        try {
            for (int i = 0; i < attempts; i++) {
                int count = pollChunkResults(results);
                expect(count >= 0, "poll returned " + count);
                if (count > 0) {
                    return new long[] {
                        results.getLong(0), results.getInt(8), results.getInt(12)
                    };
                }
                Thread.yield();
            }
            return null;
        } finally {
            pool.release(results);
        }
    }

    private static void testAsync(BufferPool pool) throws InterruptedException {
        int[] palette = {0, 1, 2};
        ByteBuffer chunk = pool.acquire(ChunkFormat.totalSize(palette.length));
        ChunkFormat.encodeInto(chunk, palette, patternIndices(), 11, 12);
        expect(submitChunkTask(42, chunk) == 0, "submit failed");
        long[] record = pollOne(pool, 10000);
        if (record == null) {
            throw new AssertionError("async result timeout");
        }
        expect(record[0] == 42, "task id=" + record[0]);
        expect(record[1] == 0, "async status=" + record[1]);
        expect(record[2] == patternSolid(), "async solid=" + record[2]);
        expect(pendingChunkTasks() == 0, "pending=" + pendingChunkTasks());
        pool.release(chunk);

        ByteBuffer bad = pool.acquire(ChunkFormat.totalSize(2));
        ChunkFormat.encodeInto(bad, new int[] {0, 1}, new int[ChunkFormat.BLOCKS], 0, 0);
        bad.putInt(0, 0);
        expect(submitChunkTask(43, bad) == 0, "bad submit failed");
        record = pollOne(pool, 10000);
        if (record == null) {
            throw new AssertionError("bad async result timeout");
        }
        expect(record[0] == 43, "bad task id=" + record[0]);
        expect(record[1] == 1, "bad async status=" + record[1]);
        pool.release(bad);
        expect(pendingChunkTasks() == 0, "pending after bad=" + pendingChunkTasks());

        expectThrows(
                IllegalArgumentException.class,
                () -> submitChunkTask(44, ByteBuffer.allocate(64)),
                "heap async buffer accepted");
    }

    private static void testPool(BufferPool pool) {
        ByteBuffer a = pool.acquire(128);
        pool.release(a);
        ByteBuffer b = pool.acquire(128);
        expect(a == b, "pool did not reuse direct buffer");
        pool.release(b);

        ByteBuffer c = pool.acquire(256);
        pool.release(c);
        expectThrows(IllegalStateException.class, () -> pool.release(c), "double release accepted");
    }

    private static long usedMemoryMb() {
        Runtime runtime = Runtime.getRuntime();
        return (runtime.totalMemory() - runtime.freeMemory()) / (1024 * 1024);
    }

    private static void stress(int calls) {
        int[] palette = {0};
        int[] indices = new int[ChunkFormat.BLOCKS];
        try (BufferPool pool = new BufferPool(1)) {
            ByteBuffer chunk = pool.acquire(ChunkFormat.totalSize(palette.length));
            ChunkFormat.encodeInto(chunk, palette, indices, 0, 0);
            System.gc();
            long memoryBefore = usedMemoryMb();
            long start = System.nanoTime();
            int checksum = 0;
            for (int i = 0; i < calls; i++) {
                checksum ^= processChunk(chunk);
            }
            long elapsed = System.nanoTime() - start;
            long memoryAfter = usedMemoryMb();
            pool.release(chunk);
            System.out.printf(
                    "stress calls=%d elapsed_ms=%.1f ns_per_call=%.1f checksum=%d used_mb_before=%d used_mb_after=%d%n",
                    calls, elapsed / 1_000_000.0, (double) elapsed / calls, checksum, memoryBefore, memoryAfter);
        }
    }

    public static void main(String[] args) throws Exception {
        System.loadLibrary("nextcraft_bridge");
        if (args.length > 0 && args[0].equals("--bench")) {
            BridgeBenchmark.run();
            return;
        }
        if (args.length > 0 && args[0].startsWith("--stress=")) {
            stress(Integer.parseInt(args[0].substring("--stress=".length())));
            return;
        }

        try (BufferPool pool = new BufferPool()) {
            testSyncChunk(pool);
            testInvalidSync(pool);
            testAsync(pool);
            testPool(pool);
        }
        stress(1_000_000);
        System.out.println("OK: NextCraft bridge stage 2 tests passed");
    }
}
