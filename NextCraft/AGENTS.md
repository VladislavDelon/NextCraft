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
