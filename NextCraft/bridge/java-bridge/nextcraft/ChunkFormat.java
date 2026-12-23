package nextcraft;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

public final class ChunkFormat {
    public static final int MAGIC = 0x3154434E;
    public static final int VERSION = 1;
    public static final int HEADER_SIZE = 32;
    public static final int BLOCKS = 16 * 384 * 16;
    public static final int MAX_PALETTE_LEN = 65536;

    private ChunkFormat() {
    }

    public static int bitsForPalette(int paletteLen) {
        if (paletteLen <= 1) {
            return 0;
        }
        return 32 - Integer.numberOfLeadingZeros(paletteLen - 1);
    }

    public static int packedDataLength(int bitsPerIndex) {
        if (bitsPerIndex == 0) {
            return 0;
        }
        return (BLOCKS * bitsPerIndex + 7) / 8;
    }

    public static int totalSize(int paletteLen) {
        int bits = bitsForPalette(paletteLen);
        return HEADER_SIZE + paletteLen * 2 + packedDataLength(bits);
    }

    public static int packedOffset(ByteBuffer buffer) {
        int paletteLen = buffer.getInt(12);
        return HEADER_SIZE + paletteLen * 2;
    }

    public static int bitsPerIndex(ByteBuffer buffer) {
        return buffer.get(24) & 0xff;
    }

    public static int paletteId(ByteBuffer buffer, int paletteIndex) {
        return buffer.getShort(HEADER_SIZE + paletteIndex * 2) & 0xffff;
    }

    public static int indexAt(ByteBuffer buffer, int blockIndex) {
        int bits = bitsPerIndex(buffer);
        if (bits == 0) {
            return 0;
        }
        int packedOffset = packedOffset(buffer);
        long bitPos = (long) blockIndex * bits;
        int bytePos = packedOffset + (int) (bitPos / 8);
        int shift = (int) (bitPos % 8);
        int value = 0;
        int bytesNeeded = (shift + bits + 7) / 8;
        for (int i = 0; i < bytesNeeded; i++) {
            value |= (buffer.get(bytePos + i) & 0xff) << (8 * i);
        }
        return (value >>> shift) & ((1 << bits) - 1);
    }

    public static byte[] encode(int[] palette, int[] indices, int chunkX, int chunkZ) {
        byte[] out = new byte[totalSize(palette.length)];
        encodeInto(ByteBuffer.wrap(out).order(ByteOrder.LITTLE_ENDIAN), palette, indices, chunkX, chunkZ);
        return out;
    }

    public static void encodeInto(ByteBuffer out, int[] palette, int[] indices, int chunkX, int chunkZ) {
        if (palette == null || indices == null) {
            throw new IllegalArgumentException("palette and indices must not be null");
        }
        if (palette.length == 0 || palette.length > MAX_PALETTE_LEN) {
            throw new IllegalArgumentException("palette length out of range");
        }
        if (indices.length != BLOCKS) {
            throw new IllegalArgumentException("indices length must be " + BLOCKS);
        }
        int bits = bitsForPalette(palette.length);
        int packedLen = packedDataLength(bits);
        if (out.capacity() != totalSize(palette.length)) {
            throw new IllegalArgumentException("buffer capacity does not match chunk format");
        }
        for (int id : palette) {
            if (id < 0 || id > 0xffff) {
                throw new IllegalArgumentException("palette id out of u16 range");
            }
        }
        if (bits > 0) {
            int limit = 1 << bits;
            for (int index : indices) {
                if (index < 0 || index >= limit) {
                    throw new IllegalArgumentException("packed index out of range");
                }
            }
        }

        out.order(ByteOrder.LITTLE_ENDIAN);
        out.putInt(0, MAGIC);
        out.putShort(4, (short) VERSION);
        out.putShort(6, (short) HEADER_SIZE);
        out.putInt(8, BLOCKS);
        out.putInt(12, palette.length);
        out.putInt(16, chunkX);
        out.putInt(20, chunkZ);
        out.put(24, (byte) bits);
        out.put(25, (byte) 0);
        out.put(26, (byte) 0);
        out.put(27, (byte) 0);
        out.putInt(28, packedLen);
        for (int i = 0; i < palette.length; i++) {
            out.putShort(HEADER_SIZE + i * 2, (short) palette[i]);
        }

        int packedOffset = HEADER_SIZE + palette.length * 2;
        int byteIndex = 0;
        int acc = 0;
        int accBits = 0;
        for (int index : indices) {
            for (int bit = 0; bit < bits; bit++) {
                if (((index >>> bit) & 1) != 0) {
                    acc |= 1 << accBits;
                }
                accBits++;
                if (accBits == 8) {
                    out.put(packedOffset + byteIndex++, (byte) acc);
                    acc = 0;
                    accBits = 0;
                }
            }
        }
        if (accBits > 0) {
            out.put(packedOffset + byteIndex, (byte) acc);
        }
    }
}
