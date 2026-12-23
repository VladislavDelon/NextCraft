package net.nextcraft.neoforge;

import com.mojang.logging.LogUtils;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import nextcraft.NativeBridge;
import org.slf4j.Logger;

public final class NativeLoader {
    private static final Logger LOGGER = LogUtils.getLogger();
    private static final Object LOCK = new Object();
    private static volatile LoadResult cached;

    private NativeLoader() {
    }

    public record LoadResult(boolean loaded, String path, String message) {
    }

    public static LoadResult ensureLoaded() {
        LoadResult result = cached;
        if (result != null) {
            return result;
        }
        synchronized (LOCK) {
            result = cached;
            if (result == null) {
                result = loadInternal();
                cached = result;
            }
            return result;
        }
    }

    public static String describe() {
        String os = System.getProperty("os.name", "unknown");
        String arch = System.getProperty("os.arch", "unknown");
        String property = System.getProperty("nextcraft.native.path", "");
        List<String> candidates = new ArrayList<>();
        for (Path candidate : candidatePaths()) {
            candidates.add(candidate + " [" + (Files.isRegularFile(candidate) ? "exists" : "missing") + "]");
        }
        return "os=" + os + ", arch=" + arch + ", supported=" + isSupportedPlatform()
                + ", property=" + (property.isEmpty() ? "<unset>" : property)
                + ", candidates=" + candidates;
    }

    private static LoadResult loadInternal() {
        if (!isSupportedPlatform()) {
            return new LoadResult(false, "", "unsupported platform " + platformDescription());
        }
        Path dll = findLibrary();
        if (dll == null) {
            return new LoadResult(false, "", "native library not found; " + describe());
        }
        try {
            long size = Files.size(dll);
            if (size <= 0) {
                return new LoadResult(false, dll.toString(), "native library is empty");
            }
            if (!Files.isReadable(dll)) {
                return new LoadResult(false, dll.toString(), "native library is not readable");
            }
        } catch (IOException exception) {
            return new LoadResult(false, dll.toString(), "cannot inspect native library: " + exception);
        }
        try {
            NativeBridge.load(dll.toString());
            LOGGER.info("NextCraft native bridge loaded from {}", dll);
            return new LoadResult(true, dll.toString(), "loaded");
        } catch (Throwable throwable) {
            LOGGER.error("Failed to load NextCraft native bridge from {}", dll, throwable);
            return new LoadResult(false, dll.toString(), "System.load failed: " + throwable);
        }
    }

    private static Path findLibrary() {
        for (Path candidate : candidatePaths()) {
            if (Files.isRegularFile(candidate)) {
                return candidate;
            }
        }
        return null;
    }

    private static Set<Path> candidatePaths() {
        Set<Path> candidates = new LinkedHashSet<>();
        String property = System.getProperty("nextcraft.native.path");
        if (property != null && !property.isBlank()) {
            candidates.add(Paths.get(property));
        }

        String libraryPath = System.getProperty("java.library.path", "");
        if (!libraryPath.isBlank()) {
            for (String entry : libraryPath.split(java.util.regex.Pattern.quote(java.io.File.pathSeparator))) {
                if (!entry.isBlank()) {
                    candidates.add(Paths.get(entry).resolve(libraryFileName()));
                }
            }
        }

        Path userDir = Paths.get(System.getProperty("user.dir", "."));
        for (int depth = 0; depth <= 4; depth++) {
            Path base = userDir;
            for (int i = 0; i < depth; i++) {
                base = base.getParent();
                if (base == null) {
                    break;
                }
            }
            if (base != null) {
                candidates.add(base.resolve("target").resolve("release").resolve(libraryFileName()));
                candidates.add(base.resolve(libraryFileName()));
            }
        }
        return candidates;
    }

    private static String libraryFileName() {
        String os = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        if (os.contains("win")) {
            return "nextcraft_bridge.dll";
        }
        if (os.contains("mac") || os.contains("darwin")) {
            return "libnextcraft_bridge.dylib";
        }
        return "libnextcraft_bridge.so";
    }

    private static boolean isSupportedPlatform() {
        String os = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        String arch = System.getProperty("os.arch", "").toLowerCase(Locale.ROOT);
        boolean windowsX64 = os.contains("win") && (arch.contains("amd64") || arch.contains("x86_64") || arch.contains("x64"));
        boolean linuxX64 = os.contains("linux") && (arch.contains("amd64") || arch.contains("x86_64"));
        boolean macArmOrIntel = (os.contains("mac") || os.contains("darwin")) && (arch.contains("aarch64") || arch.contains("x86_64"));
        return windowsX64 || linuxX64 || macArmOrIntel;
    }

    private static String platformDescription() {
        return System.getProperty("os.name", "unknown") + "/" + System.getProperty("os.arch", "unknown");
    }
}
