package io.github.adrientetar.fontc

import com.google.common.truth.Truth.assertThat
import io.github.adrientetar.harfbuzz.TableOverrides
import io.github.adrientetar.harfbuzz.VirtualHarfBuzzFont
import kotlin.test.Test
import kotlin.test.assertFailsWith

class FontcTest {

    private fun glyph(
        name: String,
        codepoint: Int? = null,
        width: Double = 600.0,
        category: GlyphCategory? = GlyphCategory.BASE,
        anchors: List<Anchor> = emptyList(),
    ) = GlyphInput(
        name = name,
        codepoints = if (codepoint != null) listOf(codepoint.toUInt()) else emptyList(),
        width = width,
        category = category,
        anchors = anchors,
    )

    private fun layoutInput(
        glyphs: List<GlyphInput>,
        kernGroups1: Map<String, List<String>> = emptyMap(),
        kernGroups2: Map<String, List<String>> = emptyMap(),
        kernPairs: List<KernPair> = emptyList(),
        feaSource: String = "",
    ) = LayoutInput(
        unitsPerEm = 1000u,
        glyphs = glyphs,
        kernGroups1 = kernGroups1,
        kernGroups2 = kernGroups2,
        kernPairs = kernPairs,
        feaSource = feaSource,
    )

    private fun createVirtualFont(input: LayoutInput, tables: LayoutTables): VirtualHarfBuzzFont {
        val glyphOrder = input.glyphs.map { it.name }
        val unicodeToGid = buildMap {
            input.glyphs.forEachIndexed { gid, g ->
                for (cp in g.codepoints) {
                    put(cp.toInt(), gid)
                }
            }
        }
        val hAdvances = input.glyphs.map { it.width.toInt() }.toIntArray()
        return VirtualHarfBuzzFont(
            upem = input.unitsPerEm.toInt(),
            glyphOrder = glyphOrder,
            unicodeToGid = unicodeToGid,
            hAdvances = hAdvances,
            tableOverrides = TableOverrides(
                gsub = tables.gsub,
                gpos = tables.gpos,
                gdef = tables.gdef,
            ),
        )
    }

    @Test
    fun testFontcVersion() {
        val version = fontcVersion()
        assertThat(version).isNotEmpty()
        assertThat(version).matches("\\d+\\.\\d+\\.\\d+")
    }

    @Test
    fun testKerningWithGroupsAndAutomaticCode() {
        val input = LayoutInput(
            unitsPerEm = 1000u,
            glyphs = listOf(
                glyph(".notdef", width = 500.0, category = null),
                glyph("A", 'A'.code, width = 600.0),
                glyph("Aacute", 0x00C1, width = 600.0),
                glyph("V", 'V'.code, width = 600.0),
                glyph("W", 'W'.code, width = 700.0),
            ),
            kernGroups1 = mapOf("A" to listOf("A", "Aacute")),
            kernGroups2 = mapOf("V" to listOf("V", "W")),
            kernPairs = listOf(
                KernPair(KernSide.Group("A"), KernSide.Group("V"), -50.0),
                KernPair(KernSide.Glyph("A"), KernSide.Glyph("W"), -80.0),
            ),
            feaSource = """
                languagesystem DFLT dflt;
                languagesystem latn dflt;
                feature kern {
                    pos V A -10;
                    # Automatic Code
                    pos A A -20;
                } kern;
            """.trimIndent(),
        )

        val result = compileLayout(input)
        assertThat(result.diagnostics).isEmpty()
        val tables = requireNotNull(result.tables)
        assertThat(tables.gpos).isNotNull()

        createVirtualFont(input, tables).use { font ->
            // Group-to-group kern: A + V = 600 - 50 = 550
            val av = font.shape("AV")
            assertThat(av).hasSize(2)
            assertThat(av[0].xAdvance).isEqualTo(550)
            assertThat(av[1].xAdvance).isEqualTo(600)

            // Group member Aacute + V = 600 - 50 = 550
            val aacuteV = font.shape("\u00C1V")
            assertThat(aacuteV[0].xAdvance).isEqualTo(550)

            // Exception glyph-to-glyph pair overrides group kern: A + W = 600 - 80 = 520
            val aw = font.shape("AW")
            assertThat(aw[0].xAdvance).isEqualTo(520)

            // User kern before # Automatic Code: V + A = 600 - 10 = 590
            val va = font.shape("VA")
            assertThat(va[0].xAdvance).isEqualTo(590)

            // User kern after # Automatic Code: A + A = 600 - 20 = 580
            val aa = font.shape("AA")
            assertThat(aa[0].xAdvance).isEqualTo(580)
        }

        // Without # Automatic Code, user `feature kern` replaces automatic kerning
        val manualOnly = input.copy(
            feaSource = """
                languagesystem DFLT dflt;
                languagesystem latn dflt;
                feature kern {
                    pos V A -10;
                } kern;
            """.trimIndent(),
        )
        val manualResult = compileLayout(manualOnly)
        assertThat(manualResult.diagnostics).isEmpty()
        createVirtualFont(manualOnly, requireNotNull(manualResult.tables)).use { font ->
            assertThat(font.shape("AV")[0].xAdvance).isEqualTo(600)
            assertThat(font.shape("VA")[0].xAdvance).isEqualTo(590)
        }
    }

    @Test
    fun testCursiveAttachment() {
        val input = layoutInput(
            glyphs = listOf(
                glyph(".notdef", width = 500.0, category = null),
                glyph(
                    name = "beh",
                    codepoint = 0x0628,
                    width = 500.0,
                    category = GlyphCategory.BASE,
                    anchors = listOf(
                        Anchor("entry", 450.0, 100.0),
                        Anchor("exit", 50.0, 200.0),
                    ),
                ),
                glyph(
                    name = "teh",
                    codepoint = 0x062A,
                    width = 500.0,
                    category = GlyphCategory.BASE,
                    anchors = listOf(
                        Anchor("entry", 450.0, 100.0),
                        Anchor("exit", 50.0, 200.0),
                    ),
                ),
            ),
        )

        val result = compileLayout(input)
        assertThat(result.diagnostics).isEmpty()
        val tables = requireNotNull(result.tables)
        assertThat(tables.gpos).isNotNull()

        createVirtualFont(input, tables).use { font ->
            // Arabic RTL visual order is [teh, beh]: beh's exit (y=200) aligns to teh's entry (y=100),
            // shifting beh vertically by 100 - 200 = -100.
            val shaped = font.shape("\u0628\u062A")
            assertThat(shaped).hasSize(2)
            assertThat(shaped.map { it.yOffset }).containsExactly(0, -100).inOrder()
        }
    }

    @Test
    fun testMarkToBaseAndMarkToMark() {
        val input = layoutInput(
            glyphs = listOf(
                glyph(".notdef", width = 500.0, category = null),
                glyph(
                    name = "A",
                    codepoint = 'A'.code,
                    width = 600.0,
                    category = GlyphCategory.BASE,
                    anchors = listOf(Anchor("top", 300.0, 700.0)),
                ),
                glyph(
                    name = "acutecomb",
                    codepoint = 0x0301,
                    width = 0.0,
                    category = GlyphCategory.MARK,
                    anchors = listOf(
                        Anchor("_top", 0.0, 500.0),
                        Anchor("top", 0.0, 750.0),
                    ),
                ),
                glyph(
                    name = "tildecomb",
                    codepoint = 0x0303,
                    width = 0.0,
                    category = GlyphCategory.MARK,
                    anchors = listOf(Anchor("_top", 0.0, 520.0)),
                ),
            ),
        )

        val result = compileLayout(input)
        assertThat(result.diagnostics).isEmpty()
        val tables = requireNotNull(result.tables)
        assertThat(tables.gpos).isNotNull()
        assertThat(tables.gdef).isNotNull()

        createVirtualFont(input, tables).use { font ->
            // Mark-to-base: acutecomb positioned relative to A's top(300, 700) from _top(0, 500)
            val baseMark = font.shape("A\u0301")
            assertThat(baseMark).hasSize(2)
            assertThat(baseMark[1].xOffset).isEqualTo(300 - 600)
            assertThat(baseMark[1].yOffset).isEqualTo(700 - 500)

            // Mark-to-mark: tildecomb stacked on acutecomb's top(0, 750) from _top(0, 520)
            val stacked = font.shape("A\u0301\u0303")
            assertThat(stacked).hasSize(3)
            assertThat(stacked[1].xOffset).isEqualTo(-300)
            assertThat(stacked[1].yOffset).isEqualTo(200)
            assertThat(stacked[2].xOffset).isEqualTo(-300)
            assertThat(stacked[2].yOffset).isEqualTo(200 + (750 - 520))
        }
    }

    @Test
    fun testLigatureAnchors() {
        val input = layoutInput(
            glyphs = listOf(
                glyph(".notdef", width = 500.0, category = null),
                glyph("f", 'f'.code, width = 300.0, category = GlyphCategory.BASE),
                glyph("i", 'i'.code, width = 300.0, category = GlyphCategory.BASE),
                glyph(
                    name = "f_i",
                    width = 600.0,
                    category = GlyphCategory.LIGATURE,
                    anchors = listOf(
                        Anchor("top_1", 150.0, 700.0),
                        Anchor("top_2", 450.0, 700.0),
                    ),
                ),
                glyph(
                    name = "acutecomb",
                    codepoint = 0x0301,
                    width = 0.0,
                    category = GlyphCategory.MARK,
                    anchors = listOf(Anchor("_top", 0.0, 500.0)),
                ),
            ),
            feaSource = """
                languagesystem DFLT dflt;
                languagesystem latn dflt;
                feature liga {
                    lookupflag IgnoreMarks;
                    sub f i by f_i;
                } liga;
            """.trimIndent(),
        )

        val result = compileLayout(input)
        assertThat(result.diagnostics).isEmpty()
        val tables = requireNotNull(result.tables)
        assertThat(tables.gsub).isNotNull()
        assertThat(tables.gpos).isNotNull()
        assertThat(tables.gdef).isNotNull()

        createVirtualFont(input, tables).use { font ->
            // Mark on 1st ligature component (top_1 at x=150)
            val markOnFirst = font.shape("f\u0301i")
            assertThat(markOnFirst).hasSize(2)
            assertThat(markOnFirst[0].codepoint).isEqualTo(3) // f_i GID
            assertThat(markOnFirst[1].xOffset).isEqualTo(150 - 600)
            assertThat(markOnFirst[1].yOffset).isEqualTo(700 - 500)

            // Mark on 2nd ligature component (top_2 at x=450)
            val markOnSecond = font.shape("fi\u0301")
            assertThat(markOnSecond).hasSize(2)
            assertThat(markOnSecond[0].codepoint).isEqualTo(3) // f_i GID
            assertThat(markOnSecond[1].xOffset).isEqualTo(450 - 600)
            assertThat(markOnSecond[1].yOffset).isEqualTo(700 - 500)
        }
    }

    @Test
    fun testFeaSyntaxErrorReturnsDiagnosticsWithSpan() {
        val input = layoutInput(
            glyphs = listOf(
                glyph(".notdef", width = 500.0, category = null),
                glyph("A", 'A'.code, width = 600.0),
            ),
            feaSource = "feature liga {\n    sub A by\n} liga;\n",
        )

        val result = compileLayout(input)
        assertThat(result.tables).isNull()
        assertThat(result.diagnostics).isNotEmpty()
        assertThat(result.diagnostics[0].severity).isEqualTo(Severity.ERROR)
        val range = requireNotNull(result.diagnostics[0].range)
        assertThat(range.startLine.toInt()).isAtLeast(2)
    }

    @Test
    fun testValidateFea() {
        val order = listOf(".notdef", "f", "i", "fi")

        val valid = validateFea("feature liga {\n    sub f i by fi;\n} liga;\n", order)
        assertThat(valid).isEmpty()

        val undefinedGlyph = validateFea("feature liga {\n    sub missing by fi;\n} liga;\n", order)
        assertThat(undefinedGlyph).isNotEmpty()
        assertThat(undefinedGlyph[0].severity).isEqualTo(Severity.ERROR)
        assertThat(undefinedGlyph[0].range?.startLine).isEqualTo(2u)
    }

    @Test
    fun testInvalidInputThrowsLayoutException() {
        assertFailsWith<LayoutException.InvalidInput> {
            compileLayout(layoutInput(glyphs = emptyList()))
        }

        assertFailsWith<LayoutException.InvalidInput> {
            compileLayout(layoutInput(glyphs = listOf(glyph("A", 'A'.code))))
        }

        assertFailsWith<LayoutException.InvalidInput> {
            compileLayout(
                layoutInput(
                    glyphs = listOf(
                        glyph(".notdef", width = 500.0, category = null),
                        glyph("A", 'A'.code),
                        glyph("A", 'A'.code),
                    )
                )
            )
        }
    }
}
