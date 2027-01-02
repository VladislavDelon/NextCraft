package net.nextcraft.skinmodel;

import com.mojang.logging.LogUtils;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.renderer.entity.EntityRenderDispatcher;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.entity.player.PlayerRenderer;
import net.minecraft.client.resources.PlayerSkin;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.world.entity.player.Player;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.loading.FMLPaths;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.client.event.EntityRenderersEvent;
import net.neoforged.neoforge.client.event.ScreenEvent;
import org.slf4j.Logger;

import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;

/**
 * Applies the skin arm model picked in the NextCraft launcher. Minecraft decides
 * the model (wide Steve / slim Alex) from the player skin; offline players have
 * none, so the game always uses whatever the default skin dictates. This mod
 * swaps the "wide" player renderer for a slim-built one when the launcher wrote
 * {@code alex} into {@code nextcraft-skin-model.txt} in the game directory.
 */
@Mod(value = SkinModelMod.MODID, dist = Dist.CLIENT)
public class SkinModelMod {
    public static final String MODID = "nextcraft_skinmodel";
    private static final Logger LOGGER = LogUtils.getLogger();
    private static final String PREF_FILE = "nextcraft-skin-model.txt";

    private final boolean slim;

    public SkinModelMod(IEventBus modEventBus) {
        this.slim = readPreference();
        modEventBus.addListener(this::onAddLayers);
        NeoForge.EVENT_BUS.addListener(this::onTitleScreenInit);
        LOGGER.info("NextCraft skin model preference: {}", slim ? "alex" : "steve");
    }

    /**
     * Hides the "Minecraft Realms" button on the title screen — the launcher
     * serves offline players, for whom Realms is dead UI.
     */
    private void onTitleScreenInit(ScreenEvent.Init.Post event) {
        if (!(event.getScreen() instanceof TitleScreen)) return;
        for (var listener : event.getListenersList()) {
            if (!(listener instanceof AbstractWidget widget)) continue;
            var contents = widget.getMessage().getContents();
            if (contents instanceof TranslatableContents key) {
                LOGGER.info("NextCraft: title screen button key = {}", key.getKey());
                if (key.getKey() != null && (key.getKey().contains("online") || key.getKey().contains("realms"))) {
                    widget.visible = false;
                    widget.active = false;
                    LOGGER.info("NextCraft: hid the title screen button {}", key.getKey());
                }
            }
        }
    }

    private static boolean readPreference() {
        try {
            Path file = FMLPaths.GAMEDIR.get().resolve(PREF_FILE);
            if (Files.isRegularFile(file)) {
                return Files.readString(file).trim().equalsIgnoreCase("alex");
            }
        } catch (Throwable throwable) {
            LOGGER.warn("NextCraft: could not read {}", PREF_FILE, throwable);
        }
        return false;
    }

    /**
     * Runs after every (re)build of the player renderers. For "alex" the WIDE
     * entry is replaced by a slim renderer, so every offline player renders with
     * the Alex arm model; SLIM stays untouched.
     */
    private void onAddLayers(EntityRenderersEvent.AddLayers event) {
        if (!slim) return;
        try {
            EntityRenderDispatcher dispatcher = Minecraft.getInstance().getEntityRenderDispatcher();
            Field field = EntityRenderDispatcher.class.getDeclaredField("playerRenderers");
            field.setAccessible(true);
            @SuppressWarnings("unchecked")
            Map<PlayerSkin.Model, EntityRenderer<? extends Player>> current =
                    (Map<PlayerSkin.Model, EntityRenderer<? extends Player>>) field.get(dispatcher);
            Map<PlayerSkin.Model, EntityRenderer<? extends Player>> swapped = new HashMap<>(current);
            swapped.put(PlayerSkin.Model.WIDE, new PlayerRenderer(event.getContext(), true));
            field.set(dispatcher, Map.copyOf(swapped));
            LOGGER.info("NextCraft: applied the alex (slim) player model");
        } catch (Throwable throwable) {
            LOGGER.error("NextCraft: failed to apply the alex player model", throwable);
        }
    }
}
