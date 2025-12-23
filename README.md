<div align="center">

kotlin-fontc
============

**Kotlin bindings for [fontc](https://github.com/googlefonts/fontc), Google's Rust-based font compiler.**

[![Kotlin](https://img.shields.io/badge/Language-Kotlin-7f52ff.svg)](https://kotlinlang.org/)
[![Apache 2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE.txt)
[![Maven central](https://img.shields.io/maven-central/v/io.github.adrientetar/kotlin-fontc?color=brightgreen)](https://central.sonatype.com/artifact/io.github.adrientetar/kotlin-fontc)

</div>

[fontc](https://github.com/googlefonts/fontc) is a fast, production-quality font compiler that can generate OTF/TTF binaries from source formats like UFO, .glyphs, and .designspace files.

This library provides Kotlin bindings to fontc using Mozilla's [UniFFI](https://mozilla.github.io/uniffi-rs/) toolchain.

Maven library
-------------

```kotlin
repositories {
    mavenCentral()
}

val fontcVersion = "1.0.0"
val fontcTarget = run {
    val osName = System.getProperty("os.name").lowercase()
    val archName = System.getProperty("os.arch").lowercase()

    val os = when {
        "mac" in osName || "darwin" in osName -> "macos"
        "windows" in osName -> "windows"
        else -> "linux"
    }
    val arch = when (archName) {
        "aarch64", "arm64" -> "arm64"
        else -> "x64"
    }
    "$os-$arch"
}

dependencies {
    implementation("io.github.adrientetar:kotlin-fontc:$fontcVersion")
    runtimeOnly("io.github.adrientetar:kotlin-fontc:$fontcVersion:$fontcTarget")
}
```

Usage
-----

```kotlin
import io.github.adrientetar.fontc.*

// Compile a .glyphs file from disk
val result = try {
    compileFontFromPath(
        sourcePath = "/path/to/MyFont.glyphs",
        outputDir = "/path/to/output"
    )
} catch (e: CompileException) {
    // Possible subclasses include:
    // ParseException, ValidationException, CompilationException, IoException
    error("fontc failed: ${e.reason}")
}

// Files are written to disk
for (font in result.fonts) {
    println("Exported: ${font.path}")  // e.g., /path/to/output/MyFont.ttf
}

// Or compile from in-memory .glyphs source
val glyphsSource = """
{
.appVersion = "1225";
classes = ();
...
}
"""

val result = compileFont(
    source = glyphsSource,
    format = SourceFormat.GLYPHS,
    outputDir = "/path/to/output",
    options = CompileOptions(
        buildStatic = true,
        buildVariable = false,
        instances = null
    )
)
```

Development
-----------

To build this library, you need:

- [Rust](https://rustup.rs/) (latest stable version) with the `cargo` build tool in your PATH
- JDK 11 or higher

```bash
# Build
./gradlew build

# Run Rust tests
cargo test

# Run Kotlin tests (after building bindings)
./gradlew test
```
