package nextcraft;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Locale;

public final class BridgeBenchmark {
    private BridgeBenchmark() {
    }

    public static void run() {
        int[] sizes = {4096, 200 * 1024, 4 * 1024 * 1024};
        int[] iterations = {5000, 500, 50};
        int warmup = 100;
        System.out.println("size_bytes,iterations,ns_per_call,mb_per_s");
        for (int i = 0; i < sizes.length; i++) {
            int size = sizes[i];
            ByteBuffer buffer = ByteBuffer.allocateDirect(size).order(ByteOrder.LITTLE_ENDIAN);
            for (int p = 0; p < size; p++) {
                buffer.put(p, (byte) (p & 0xff));
            }
            for (int w = 0; w < warmup; w++) {
                Bridge.sumBuffer(buffer);
            }
            long start = System.nanoTime();
            int checksum = 0;
            for (int it = 0; it < iterations[i]; it++) {
                checksum ^= Bridge.sumBuffer(buffer);
            }
            long elapsed = System.nanoTime() - start;
            double nsPerCall = (double) elapsed / iterations[i];
            double mbPerSecond = ((double) size * iterations[i] / elapsed) * 1000.0;
            System.out.printf(Locale.US, "%d,%d,%.1f,%.1f checksum=%d%n", size, iterations[i], nsPerCall, mbPerSecond, checksum);
        }
    }
}
