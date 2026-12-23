package net.nextcraft.neoforge;

import java.nio.ByteBuffer;
import java.util.HashMap;
import java.util.Map;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.LevelChunkSection;
import nextcraft.BufferPool;
import nextcraft.ChunkFormat;

public final class MinecraftChunkAdapter {
    private MinecraftChunkAdapter() {
    }

    public static final class ConvertedChunk {
        public final ByteBuffer buffer;
        public final int expectedSolid;
        public final int paletteEntries;
        public final int sectionCount;
        public final int chunkX;
        public final int chunkZ;
        public final long elapsedNanos;

        private ConvertedChunk(ByteBuffer buffer, int expectedSolid, int paletteEntries, int sectionCount,
                int chunkX, int chunkZ, long elapsedNanos) {
            this.buffer = buffer;
            this.expectedSolid = expectedSolid;
            this.paletteEntries = paletteEntries;
            this.sectionCount = sectionCount;
            this.chunkX = chunkX;
            this.chunkZ = chunkZ;
            this.elapsedNanos = elapsedNanos;
        }
    }

    public static ConvertedChunk convert(LevelChunk chunk, BufferPool pool) {
        long start = System.nanoTime();
        LevelChunkSection[] sections = chunk.getSections();
        if (sections.length * 4096 != ChunkFormat.BLOCKS) {
            throw new IllegalArgumentException("unsupported chunk section count: " + sections.length);
        }

        int[] indices = new int[ChunkFormat.BLOCKS];
        Map<BlockState, Integer> paletteIds = new HashMap<>();
        int nextId = 1;
        int solidBlocks = 0;

        for (int sectionIndex = 0; sectionIndex < sections.length; sectionIndex++) {
            LevelChunkSection section = sections[sectionIndex];
            if (section == null) {
                continue;
            }
            for (int y = 0; y < 16; y++) {
                for (int z = 0; z < 16; z++) {
                    for (int x = 0; x < 16; x++) {
                        int index = sectionIndex * 4096 + y * 256 + z * 16 + x;
                        BlockState state = section.getBlockState(x, y, z);
                        if (state == null || state.isAir()) {
                            indices[index] = 0;
                            continue;
                        }
                        solidBlocks++;
                        Integer id = paletteIds.get(state);
                        if (id == null) {
                            if (nextId >= ChunkFormat.MAX_PALETTE_LEN) {
                                throw new IllegalArgumentException("chunk palette overflow");
                            }
                            id = nextId++;
                            paletteIds.put(state, id);
                        }
                        indices[index] = id;
                    }
                }
            }
        }

        int paletteLen = nextId;
        int[] palette = new int[paletteLen];
        for (int i = 0; i < paletteLen; i++) {
            palette[i] = i;
        }

        int chunkX = chunk.getPos().x;
        int chunkZ = chunk.getPos().z;
        ByteBuffer buffer = null;
        try {
            buffer = pool.acquire(ChunkFormat.totalSize(paletteLen));
            ChunkFormat.encodeInto(buffer, palette, indices, chunkX, chunkZ);
        } catch (Throwable throwable) {
            if (buffer != null) {
                pool.release(buffer);
            }
            throw throwable;
        }

        long elapsed = System.nanoTime() - start;
        return new ConvertedChunk(buffer, solidBlocks, paletteLen, sections.length, chunkX, chunkZ, elapsed);
    }
}
