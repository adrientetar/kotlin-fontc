<div align="center">

kotlin-fontc
============

**Kotlin bindings for [fontc](https://github.com/googlefonts/fontc), Google's Rust-based font compiler.**

[![Kotlin](https://img.shields.io/badge/Language-Kotlin-7f52ff.svg)](https://kotlinlang.org/)
[![Apache 2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE.txt)
[![Maven central](https://img.shields.io/maven-central/v/io.github.adrientetar/kotlin-fontc?color=brightgreen)](https://central.sonatype.com/artifact/io.github.adrientetar/kotlin-fontc)

</div>

[fontc](https://github.com/googlefonts/fontc) is a fast, production-quality font compiler written in Rust.

This library provides Kotlin bindings to fontc using Mozilla's [UniFFI](https://mozilla.github.io/uniffi-rs/) toolchain. Currently it exposes fontc's in-memory OpenType layout compilation pipeline (`GSUB`, `GPOS`, `GDEF` — including kerning, mark/mkmk, cursive attachment, and `# Automatic Code` insertion) and FEA validation diagnostics.

Maven library
-------------

```kotlin
repositories {
    mavenCentral()
}

val fontcVersion = "1.0.0"
val fontcTarget = run {
    val os = System.getProperty("os.name").lowercase()
    val arch = System.getProperty("os.arch").lowercase()

    val osPart = when {
        "mac" in os || "darwin" in os -> "macos"
        "windows" in os -> "windows"
        else -> "linux"
    }
    val archPart = when (arch) {
        "aarch64", "arm64" -> "arm64"
        else -> "x64"
    }
    "$osPart-$archPart"
}

dependencies {
    implementation("io.github.adrientetar:kotlin-fontc:$fontcVersion")
    runtimeOnly("io.github.adrientetar:kotlin-fontc:$fontcVersion:$fontcTarget")
}
```

Usage
-----

### Compiling OpenType layout tables (`GSUB` / `GPOS` / `GDEF`)

```kotlin
import io.github.adrientetar.fontc.*

val input = LayoutInput(
    unitsPerEm = 1000u,
    glyphs = listOf(
        GlyphInput(".notdef", emptyList(), width = 500.0, category = null, anchors = emptyList()),
        GlyphInput(
            name = "A",
            codepoints = listOf('A'.code.toUInt()),
            width = 600.0,
            category = GlyphCategory.BASE,
            anchors = listOf(Anchor("top", 300.0, 700.0)),
        ),
        GlyphInput("V", listOf('V'.code.toUInt()), width = 600.0, category = GlyphCategory.BASE, anchors = emptyList()),
        GlyphInput(
            name = "acutecomb",
            codepoints = listOf(0x0301u),
            width = 0.0,
            category = GlyphCategory.MARK,
            anchors = listOf(Anchor("_top", 0.0, 500.0)),
        ),
    ),
    kernGroups1 = mapOf("A" to listOf("A")),
    kernGroups2 = mapOf("V" to listOf("V")),
    kernPairs = listOf(
        KernPair(KernSide.Group("A"), KernSide.Group("V"), -50.0),
    ),
    feaSource = """
        languagesystem DFLT dflt;
        languagesystem latn dflt;
        feature kern {
            # Automatic Code
        } kern;
    """.trimIndent(),
)

val result = compileLayout(input)
if (result.tables != null) {
    val gsub: ByteArray? = result.tables.gsub
    val gpos: ByteArray? = result.tables.gpos
    val gdef: ByteArray? = result.tables.gdef
} else {
    for (diag in result.diagnostics) {
        println("${diag.severity}: ${diag.message} at ${diag.range}")
    }
}
```

### Validating FEA source

For fast syntax and glyph/lookup validation without building kerning or layout tables:

```kotlin
val diagnostics = validateFea(
    feaSource = "feature liga { sub f i by fi; } liga;",
    glyphOrder = listOf(".notdef", "f", "i", "fi"),
)
```

Development
-----------

To build this library, you need:

- [Rust](https://rustup.rs/) (latest stable version) with the `cargo` build tool in your PATH
- JDK 21 (the library targets JVM 11 bytecode; tests run on JDK 21)

```bash
# Build
./gradlew build

# Run Rust tests
cargo test

# Run Kotlin tests (also builds Rust library and bindings)
./gradlew test
```
