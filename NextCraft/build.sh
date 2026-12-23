#!/bin/sh
set -e
cargo test --release
cargo build --release
javac -d target/java bridge/java-bridge/nextcraft/*.java
java -Djava.library.path=target/release -cp target/java nextcraft.Bridge
