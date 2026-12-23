package net.nextcraft.neoforge;

import com.mojang.logging.LogUtils;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.server.ServerStartedEvent;
import net.neoforged.neoforge.event.server.ServerStartingEvent;
import nextcraft.BufferPool;
import nextcraft.NativeBridge;
import org.slf4j.Logger;

@Mod(NextCraftNeoForgeMod.MODID)
public class NextCraftNeoForgeMod {
    public static final String MODID = "nextcraft";
    public static final Logger LOGGER = LogUtils.getLogger();

    public NextCraftNeoForgeMod(IEventBus modEventBus, ModContainer modContainer) {
        LOGGER.info("NextCraft NeoForge mod constructing");
        modEventBus.addListener(this::commonSetup);
        NeoForge.EVENT_BUS.addListener(NextCraftCommands::onRegisterCommands);
        NeoForge.EVENT_BUS.addListener(this::onServerStarting);
        NeoForge.EVENT_BUS.addListener(this::onServerStarted);
    }

    private void commonSetup(FMLCommonSetupEvent event) {
        LOGGER.info("NextCraft common setup");
        LOGGER.info("NextCraft native bridge status: {}", NativeLoader.describe());
    }

    private void onServerStarting(ServerStartingEvent event) {
        BridgeSelfTest.runAutomatic(LOGGER);
    }

    private void onServerStarted(ServerStartedEvent event) {
        try (BufferPool pool = new BufferPool()) {
            ServerLevel overworld = event.getServer().overworld();
            ChunkAccess access = overworld.getChunk(0, 0);
            if (!(access instanceof LevelChunk chunk)) {
                LOGGER.warn("NextCraft chunk auto test skipped: spawn chunk is not LevelChunk");
                return;
            }
            MinecraftChunkAdapter.ConvertedChunk converted = MinecraftChunkAdapter.convert(chunk, pool);
            try {
                int solid = NativeBridge.processChunk(converted.buffer);
                boolean ok = solid == converted.expectedSolid;
                LOGGER.info(
                        "NextCraft chunk auto test {}: chunk {},{} sections={} palette={} nonAir={} bytes={} solid={} convertMs={}",
                        ok ? "OK" : "FAIL", converted.chunkX, converted.chunkZ, converted.sectionCount,
                        converted.paletteEntries, converted.expectedSolid, converted.buffer.capacity(),
                        solid, converted.elapsedNanos / 1_000_000.0);
            } finally {
                pool.release(converted.buffer);
            }
        } catch (Throwable throwable) {
            LOGGER.error("NextCraft chunk auto test failed", throwable);
        }
    }
}
