package nextcraft;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

public final class Bridge {
    private static native int processChunk(ByteBuffer buffer);

    private static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    public static void main(String[] args) {
        System.loadLibrary("nextcraft_bridge");
        int blocks = 16 * 384 * 16;
        ByteBuffer chunk = ByteBuffer.allocateDirect(blocks * 2).order(ByteOrder.LITTLE_ENDIAN);
        for (int i = 0; i < blocks; i += 2) chunk.putShort(i * 2, (short) 1);
        int solid = processChunk(chunk);
        check(solid == blocks / 2, "solid=" + solid);
        check(chunk.getShort(0) == 2 && chunk.getShort(2) == 0, "data not changed");
        check(processChunk(ByteBuffer.allocate(8)) == -1, "heap buffer accepted");
        System.out.println("OK: Java -> Rust -> Java, blocks=" + blocks + ", solid=" + solid);
    }
}
