package net.nextcraft.neoforge;

import com.mojang.logging.LogUtils;
import java.nio.ByteBuffer;
import nextcraft.BufferPool;
import nextcraft.ChunkFormat;
import nextcraft.NativeBridge;
import org.slf4j.Logger;

public final class BridgeSelfTest {
    private static final Logger LOGGER = LogUtils.getLogger();

    private BridgeSelfTest() {
    }

    public record TestResult(boolean success, String message) {
    }

    public static TestResult runSynthetic() {
        NativeLoader.LoadResult load = NativeLoader.ensureLoaded();
        if (!load.loaded()) {
            return new TestResult(false, "native bridge not loaded: " + load.message());
        }
        try (BufferPool pool = new BufferPool()) {
            int[] palette = {0, 1};
            int[] indices = new int[ChunkFormat.BLOCKS];
            int expectedSolid = 0;
            for (int i = 0; i < indices.length; i++) {
                boolean solid = i % 4 != 0;
                indices[i] = solid ? 1 : 0;
                if (solid) {
                    expectedSolid++;
                }
            }

            ByteBuffer chunk = pool.acquire(ChunkFormat.totalSize(palette.length));
            try {
                ChunkFormat.encodeInto(chunk, palette, indices, 0, 0);
                int solid = NativeBridge.processChunk(chunk);
                if (solid != expectedSolid) {
                    return new TestResult(false, "solid mismatch: expected=" + expectedSolid + " actual=" + solid);
                }
                if (ChunkFormat.paletteId(chunk, 1) != 2) {
                    return new TestResult(false, "palette replacement failed");
                }
            } finally {
                pool.release(chunk);
            }

            ByteBuffer bad = pool.acquire(ChunkFormat.totalSize(2));
            try {
                ChunkFormat.encodeInto(bad, new int[] {0, 1}, indices, 0, 0);
                bad.putInt(0, 0);
                try {
                    NativeBridge.processChunk(bad);
                    return new TestResult(false, "invalid chunk was accepted");
                } catch (IllegalArgumentException expected) {
                    // expected path
                }
            } finally {
                pool.release(bad);
            }

            return new TestResult(true, "synthetic chunk processed, solid=" + expectedSolid);
        } catch (Throwable throwable) {
            LOGGER.error("NextCraft bridge self test failed", throwable);
            return new TestResult(false, throwable.toString());
        }
    }

    public static void runAutomatic(Logger logger) {
        TestResult result = runSynthetic();
        if (result.success()) {
            logger.info("NextCraft bridge auto test OK: {}", result.message());
        } else {
            logger.error("NextCraft bridge auto test FAIL: {}", result.message());
        }
    }
}
