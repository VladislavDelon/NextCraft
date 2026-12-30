package net.nextcraft.neoforge;

import com.mojang.brigadier.exceptions.CommandSyntaxException;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.neoforged.neoforge.event.RegisterCommandsEvent;
import nextcraft.BufferPool;
import nextcraft.NativeBridge;

public final class NextCraftCommands {
    private NextCraftCommands() {
    }

    @SuppressWarnings("null")
    public static void onRegisterCommands(RegisterCommandsEvent event) {
        event.getDispatcher().register(Commands.literal("nextcraft_test").executes(context -> {
            CommandSourceStack source = context.getSource();
            BridgeSelfTest.TestResult result = BridgeSelfTest.runSynthetic();
            if (result.success()) {
                source.sendSuccess(() -> Component.literal("NextCraft bridge test OK: " + result.message()), false);
                return 1;
            }
            source.sendFailure(Component.literal("NextCraft bridge test FAIL: " + result.message()));
            return 0;
        }));

        event.getDispatcher().register(Commands.literal("nextcraft_chunk").executes(context -> {
            CommandSourceStack source = context.getSource();
            Player player;
            try {
                player = source.getPlayerOrException();
            } catch (CommandSyntaxException exception) {
                source.sendFailure(Component.literal("Run this command in game: " + exception.getMessage()));
                return 0;
            }

            if (!(player.level() instanceof ServerLevel level)) {
                source.sendFailure(Component.literal("Player is not in a server level"));
                return 0;
            }
            ChunkPos pos = new ChunkPos(player.blockPosition());
            ChunkAccess access = level.getChunk(pos.x, pos.z);
            if (!(access instanceof LevelChunk chunk)) {
                source.sendFailure(Component.literal("Current chunk is not available as LevelChunk"));
                return 0;
            }

            try (BufferPool pool = new BufferPool()) {
                MinecraftChunkAdapter.ConvertedChunk converted = MinecraftChunkAdapter.convert(chunk, pool);
                try {
                    int solid = NativeBridge.processChunk(converted.buffer);
                    boolean ok = solid == converted.expectedSolid;
                    String message = String.format(
                            "chunk %d,%d sections=%d palette=%d nonAir=%d bytes=%d solid=%d convertMs=%.3f",
                            converted.chunkX, converted.chunkZ, converted.sectionCount,
                            converted.paletteEntries, converted.expectedSolid, converted.buffer.capacity(),
                            solid, converted.elapsedNanos / 1_000_000.0);
                    if (ok) {
                        source.sendSuccess(() -> Component.literal("NextCraft chunk test OK: " + message), false);
                        return 1;
                    }
                    source.sendFailure(Component.literal("NextCraft chunk test FAIL: " + message));
                    return 0;
                } finally {
                    pool.release(converted.buffer);
                }
            } catch (Throwable throwable) {
                source.sendFailure(Component.literal("NextCraft chunk test error: " + throwable));
                return 0;
            }
        }));
    }
}
