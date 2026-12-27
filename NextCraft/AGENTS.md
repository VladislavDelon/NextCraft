# NextCraft Engine

Stage 2 bridge prototype: Java ↔ Rust JNI with a versioned chunk format.

## Requirements

- Windows 11, JDK 21, Rust/Cargo.
- Gradle wrapper is pinned to Gradle 8.14.9.
- Native library is built by Cargo as `target/release/nextcraft_bridge.dll`.

## Commands

Windows PowerShell from `NextCraft/`:

```powershell
.\build.ps1
.\gradlew.bat :java-bridge:check
.\gradlew.bat :java-bridge:runBenchmark
```

Linux/macOS from `NextCraft/`:

```sh
./build.sh
./gradlew :java-bridge:check
./gradlew :java-bridge:runBenchmark
```

Manual Java run after `cargo build --release`:

```powershell
java -Djava.library.path=target/release -cp target/java nextcraft.Bridge
java -Djava.library.path=target/release -cp target/java nextcraft.Bridge --bench
java -Djava.library.path=target/release -cp target/java nextcraft.Bridge --stress=1000000
```

## Chunk format v1

Fixed 32-byte little-endian header: magic `NCT1`, version `1`, block count `98304`, palette length, chunk X/Z, bits-per-index, packed length. Palette entries are `u16` block ids (`0` = air). Packed indices are LSB-first; `bits=0` means a single-entry palette and no packed payload.

Async contract: after `submitChunkTask`, the Java side must keep the direct buffer leased and must not reuse it until `pollChunkResults` returns that task id. Rust stores only the raw pointer/length for the duration of the task and does not retain it after completion.

## Stage 2.5 NeoForge module

`compatibility/neoforge` is a ModDevGradle NeoForge module for Minecraft `1.21.1` / NeoForge `21.1.238`. The bridge sources from `bridge/java-bridge` are compiled into the mod source set so NeoForge's module classloader can see `nextcraft.*` classes.

Commands inside Minecraft:

- `/nextcraft_test` — synthetic JNI chunk test plus invalid-buffer check.
- `/nextcraft_chunk` — converts the player's current chunk to NCT1 and runs Rust `processChunk`.

Automatic checks:

- `ServerStartingEvent` runs the synthetic bridge self-test.
- `ServerStartedEvent` converts overworld chunk `0,0` and compares Rust `solid` with the Java non-air count.

Build/run from `NextCraft/`:

```powershell
.\gradlew.bat :neoforge:build
.\gradlew.bat :neoforge:runServer
.\gradlew.bat :neoforge:runClient
```

The mod jar is `compatibility/neoforge/build/libs/nextcraft-0.1.0.jar`. In dev runs the native library is located through `nextcraft.native.path` (set by Gradle to `target/release/nextcraft_bridge.dll`) and then by candidate paths under `user.dir`/`java.library.path`.

## Stage L8 — NextCraft Engine

Standalone voxel engine at `engine/` (own Cargo project, NOT part of the root workspace). Rust + wgpu + winit + WGSL.

Commands from `NextCraft/engine/`:

```powershell
cargo test
cargo build --release
.\target\release\nextcraft-engine.exe --bench          # headless benchmark, ~15s
.\target\release\nextcraft-engine.exe --data-root DIR  # custom data root (worlds/, saves/, config/, logs/)
.\target\release\nextcraft-engine.exe --world NAME     # world name (default: test)
```

Layout: `src/app.rs` (event loop, chunk streaming, render), `src/gpu.rs` (wgpu init/pipeline), `src/shader.wgsl`, `src/player.rs` (FPS controller + AABB collision), `src/telemetry.rs` (FPS/frame time/1% low/CPU/RAM/draw calls), `src/block.rs`, `src/atlas.rs` (procedural texture_2d_array, 16px tiles, mipmaps), `src/worker.rs` (multithreaded chunk WorkerPool — the only generation path), `src/world/{mod,gen,mesh,greedy,save}.rs` (16x16 chunks, greedy meshing default with `--naive-mesh` fallback, own `NCE1`-style chunk save format).

Note: Gradle tasks need `JAVA_HOME` pointing at JDK 21+ (`JAVA_HOME="C:\Program Files\Eclipse Adoptium\jdk-21.0.13.10002-hotspot"`), otherwise `runBridge` fails with `UnsupportedClassVersionError`.
