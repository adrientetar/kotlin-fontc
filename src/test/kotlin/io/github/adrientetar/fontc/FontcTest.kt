package io.github.adrientetar.fontc

import com.google.common.truth.Truth.assertThat
import java.io.File
import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertFailsWith

class FontcTest {

    @Test
    fun testFontcVersion() {
        val version = fontcVersion()
        assertThat(version).isNotEmpty()
        assertThat(version).matches("\\d+\\.\\d+\\.\\d+")
    }

    @Test
    fun testCompileFontFromPathWithMissingFile() {
        val tempDir = Files.createTempDirectory("fontc-test").toFile()
        try {
            val exception = assertFailsWith<CompileException.IoException> {
                compileFontFromPath(
                    sourcePath = "/nonexistent/path/to/font.glyphs",
                    outputDir = tempDir.absolutePath,
                )
            }
            assertThat(exception.reason).contains("not found")
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun testCompileOptionsDefaults() {
        val options = CompileOptions(
            buildStatic = true,
            buildVariable = false,
            instances = null,
        )
        assertThat(options.buildStatic).isTrue()
        assertThat(options.buildVariable).isFalse()
        assertThat(options.instances).isNull()
    }

    @Test
    fun testCompileOptionsWithInstances() {
        val instances = listOf("Regular", "Bold", "Italic")
        val options = CompileOptions(
            buildStatic = true,
            buildVariable = true,
            instances = instances,
        )
        assertThat(options.instances).isEqualTo(instances)
    }

    @Test
    fun testSourceFormatEnum() {
        // Verify all enum values are accessible
        assertThat(SourceFormat.GLYPHS).isNotNull()
        assertThat(SourceFormat.UFO).isNotNull()
        assertThat(SourceFormat.DESIGNSPACE).isNotNull()
    }

    @Test
    fun testCompileFontWithInvalidGlyphsSource() {
        val tempDir = Files.createTempDirectory("fontc-test").toFile()
        try {
            val exception = assertFailsWith<CompileException> {
                compileFont(
                    source = "this is not valid glyphs format",
                    format = SourceFormat.GLYPHS,
                    outputDir = tempDir.absolutePath,
                    options = CompileOptions(
                        buildStatic = true,
                        buildVariable = false,
                        instances = null,
                    )
                )
            }
            // Should fail with parse error
            assertThat(exception).isInstanceOf(CompileException.ParseException::class.java)
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun testCompileMinimalGlyphsFont() {
        val tempDir = Files.createTempDirectory("fontc-test").toFile()
        try {
            // Minimal valid .glyphs source
            val minimalGlyphs = """
{
.appVersion = "1225";
classes = ();
customParameters = ();
date = "2024-01-01 00:00:00 +0000";
fontMaster = (
{
customParameters = ();
id = "master01";
}
);
glyphs = (
{
glyphname = ".notdef";
layers = (
{
layerId = "master01";
width = 600;
}
);
},
{
glyphname = space;
layers = (
{
layerId = "master01";
width = 200;
}
);
unicode = 0020;
}
);
instances = (
{
interpolationWeight = 100;
name = Regular;
}
);
unitsPerEm = 1000;
}
            """.trimIndent()

            val result = compileFont(
                source = minimalGlyphs,
                format = SourceFormat.GLYPHS,
                outputDir = tempDir.absolutePath,
                options = CompileOptions(
                    buildStatic = true,
                    buildVariable = false,
                    instances = null,
                )
            )

            assertThat(result.fonts).isNotEmpty()
            assertThat(result.fonts[0].path).endsWith(".ttf")

            // Verify the file was actually created
            val outputFile = File(result.fonts[0].path)
            assertThat(outputFile.exists()).isTrue()
            assertThat(outputFile.length()).isGreaterThan(0)
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun testCompiledFontRecord() {
        val font = CompiledFont(
            path = "/path/to/font.ttf",
            name = "font.ttf",
        )
        assertThat(font.path).isEqualTo("/path/to/font.ttf")
        assertThat(font.name).isEqualTo("font.ttf")
    }

    @Test
    fun testCompileWarningRecord() {
        val warning = CompileWarning(message = "Test warning")
        assertThat(warning.message).isEqualTo("Test warning")
    }

    @Test
    fun testFontCompilationResultRecord() {
        val result = FontCompilationResult(
            fonts = listOf(
                CompiledFont(path = "/path/to/font.ttf", name = "font.ttf")
            ),
            warnings = listOf(
                CompileWarning(message = "Test warning")
            ),
        )
        assertThat(result.fonts).hasSize(1)
        assertThat(result.warnings).hasSize(1)
    }
}
