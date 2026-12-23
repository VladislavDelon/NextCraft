$ErrorActionPreference = "Stop"
cargo test --release
cargo build --release
javac -d target/java bridge/java-bridge/nextcraft/Bridge.java
java "-Djava.library.path=target/release" -cp target/java nextcraft.Bridge
