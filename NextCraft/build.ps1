$ErrorActionPreference = "Stop"

$jdk = $env:JAVA_HOME
if (-not $jdk -or -not (Test-Path (Join-Path $jdk "bin\javac.exe"))) {
    $candidate = Get-ChildItem "C:\Program Files\Eclipse Adoptium\jdk-21*" -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if ($candidate) {
        $jdk = $candidate.FullName
    }
}
if (-not $jdk -or -not (Test-Path (Join-Path $jdk "bin\javac.exe"))) {
    throw "JDK 21 was not found. Install Temurin 21 or set JAVA_HOME."
}
$env:JAVA_HOME = $jdk
$env:PATH = "$jdk\bin;$env:PATH"

Push-Location $PSScriptRoot
try {
    cargo test --release
    cargo build --release
    New-Item -ItemType Directory -Force -Path target/java | Out-Null
    javac -d target/java bridge/java-bridge/nextcraft/*.java
    java "-Djava.library.path=target/release" -cp target/java nextcraft.Bridge
}
finally {
    Pop-Location
}
