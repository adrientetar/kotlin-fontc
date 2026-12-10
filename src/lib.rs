use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use fea_rs::compile::{NopVariationInfo, error::CompilerError};
use fea_rs::parse::SourceLoadError;
use fontbe::error::Error as BeError;
use fontbe::features::{
    FeatureCompilationWork, FeatureFirstPassWork, create_gather_ir_kerning_work,
    create_kern_segment_work, create_kerns_work, create_mark_work,
};
use fontbe::orchestration::Context as BeContext;
use fontdrasil::coords::NormalizedLocation;
use fontdrasil::orchestration::Access;
use fontdrasil::types::GlyphName;
use fontir::ir::{
    AnchorBuilder, FeatureSources, FeaturesSource, GdefCategories, GlyphBuilder, GlyphInstance,
    GlyphOrder, KernGroup, KernPair as IrKernPair, KernSide as IrKernSide, KerningInstance,
    KerningLocations, StaticMetadata,
};
use fontir::orchestration::{Context as FeContext, Flags};
use kurbo::Point;
use ordered_float::OrderedFloat;
use rayon::prelude::*;
use smol_str::SmolStr;
use write_fonts::dump_table;
use write_fonts::tables::gdef::GlyphClassDef;

/// OpenType GDEF glyph category, matching `public.openTypeCategories`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum GlyphCategory {
    Base,
    Ligature,
    Mark,
    Component,
}

impl From<GlyphCategory> for GlyphClassDef {
    fn from(value: GlyphCategory) -> Self {
        match value {
            GlyphCategory::Base => GlyphClassDef::Base,
            GlyphCategory::Ligature => GlyphClassDef::Ligature,
            GlyphCategory::Mark => GlyphClassDef::Mark,
            GlyphCategory::Component => GlyphClassDef::Component,
        }
    }
}

/// An anchor point on a glyph (e.g., `top`, `_top`, `top_1`, `entry`, `exit`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Anchor {
    pub name: String,
    pub x: f64,
    pub y: f64,
}

/// Per-glyph metadata required for OpenType layout compilation (no outlines).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct GlyphInput {
    pub name: String,
    pub codepoints: Vec<u32>,
    /// Advance width in font units (used to distinguish spacing vs non-spacing marks).
    pub width: f64,
    /// Optional explicit GDEF category (`public.openTypeCategories`).
    pub category: Option<GlyphCategory>,
    pub anchors: Vec<Anchor>,
}

/// One side of a kerning pair: either a glyph name or a kerning group name.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum KernSide {
    Glyph { name: String },
    Group { name: String },
}

/// A kerning pair in visual order (`first` = side 1 / `public.kern1.*`, `second` = side 2 / `public.kern2.*`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct KernPair {
    pub first: KernSide,
    pub second: KernSide,
    pub value: f64,
}

/// Single-master in-memory input for compiling GSUB, GPOS, and GDEF tables.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LayoutInput {
    pub units_per_em: u16,
    /// Exporting glyphs in glyph-ID order (`.notdef` must be first).
    pub glyphs: Vec<GlyphInput>,
    /// Side-1 kerning groups (`public.kern1.*` style): group name -> glyph names.
    pub kern_groups_1: HashMap<String, Vec<String>>,
    /// Side-2 kerning groups (`public.kern2.*` style): group name -> glyph names.
    pub kern_groups_2: HashMap<String, Vec<String>>,
    /// Kerning pairs referencing glyphs or groups from `kern_groups_1` / `kern_groups_2`.
    pub kern_pairs: Vec<KernPair>,
    /// User FEA source (supports `# Automatic Code` insertion comments).
    pub fea_source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Severity {
    Error,
    Warning,
}

/// 1-based line/column range in the FEA source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SourceRange {
    pub start_line: u32,
    pub start_column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

/// A diagnostic emitted by the FEA parser, validator, or compiler.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub range: Option<SourceRange>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LayoutTables {
    pub gsub: Option<Vec<u8>>,
    pub gpos: Option<Vec<u8>>,
    pub gdef: Option<Vec<u8>>,
}

/// Result of `compile_layout`.
///
/// When FEA parsing, validation, or compilation fails, `tables` is `None` and `diagnostics`
/// contains the structured FEA errors with source spans.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LayoutResult {
    pub tables: Option<LayoutTables>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Non-FEA errors (invalid input structure or unexpected compiler failure).
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum LayoutError {
    #[error("Invalid input: {reason}")]
    InvalidInput { reason: String },
    #[error("Compilation error: {reason}")]
    CompilationError { reason: String },
}

fn offset_to_position(source: &str, offset: usize) -> (u32, u32) {
    let mut line = 1u32;
    let mut col = 1u32;

    for (i, c) in source.char_indices() {
        if i >= offset {
            break;
        }
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }

    (line, col)
}

fn convert_diagnostics(diag_set: &fea_rs::DiagnosticSet, source: &str) -> Vec<Diagnostic> {
    diag_set
        .diagnostics()
        .iter()
        .map(|d| {
            let severity = if d.is_error() {
                Severity::Error
            } else {
                Severity::Warning
            };
            let span = d.span();
            let (start_line, start_column) = offset_to_position(source, span.start);
            let (end_line, end_column) = offset_to_position(source, span.end);
            Diagnostic {
                severity,
                message: d.text().to_string(),
                range: Some(SourceRange {
                    start_line,
                    start_column,
                    end_line,
                    end_column,
                }),
            }
        })
        .collect()
}

fn convert_compiler_error(err: &CompilerError, source: &str) -> Vec<Diagnostic> {
    if let Some(diag_set) = err.diagnostics() {
        convert_diagnostics(diag_set, source)
    } else {
        vec![Diagnostic {
            severity: Severity::Error,
            message: err.to_string(),
            range: None,
        }]
    }
}

fn populate_glyphs(
    ir_context: &FeContext,
    glyphs: &[GlyphInput],
    default_location: &NormalizedLocation,
) -> Result<(GlyphOrder, BTreeMap<GlyphName, GlyphClassDef>), LayoutError> {
    let mut glyph_order = GlyphOrder::new();
    let mut gdef_categories = BTreeMap::new();

    for glyph in glyphs {
        let name = GlyphName::new(&glyph.name);
        if glyph_order.contains(&name) {
            return Err(LayoutError::InvalidInput {
                reason: format!("Duplicate glyph name '{}'", glyph.name),
            });
        }
        glyph_order.insert(name.clone());
        if let Some(category) = glyph.category {
            gdef_categories.insert(name.clone(), category.into());
        }

        let mut glyph_builder = GlyphBuilder::new(name.clone());
        glyph_builder.codepoints = glyph.codepoints.iter().copied().collect();
        glyph_builder
            .try_add_source(
                default_location,
                GlyphInstance {
                    width: glyph.width,
                    height: None,
                    vertical_origin: None,
                    contours: Vec::new(),
                    components: Vec::new(),
                },
            )
            .map_err(|e| LayoutError::InvalidInput {
                reason: format!("Glyph '{}': {e}", glyph.name),
            })?;
        let ir_glyph = glyph_builder.build().map_err(|e| LayoutError::InvalidInput {
            reason: format!("Glyph '{}': {e}", glyph.name),
        })?;
        ir_context.glyphs.set(ir_glyph);

        if !glyph.anchors.is_empty() {
            let mut anchor_builder = AnchorBuilder::new(name.clone());
            for anchor in &glyph.anchors {
                anchor_builder
                    .add(
                        SmolStr::new(&anchor.name),
                        default_location.clone(),
                        Point::new(anchor.x, anchor.y),
                    )
                    .map_err(|e| LayoutError::InvalidInput {
                        reason: format!("Anchor '{}' on '{}': {e}", anchor.name, glyph.name),
                    })?;
            }
            let ir_anchors = anchor_builder.build().map_err(|e| LayoutError::InvalidInput {
                reason: format!("Anchors on '{}': {e}", glyph.name),
            })?;
            ir_context.anchors.set(ir_anchors);
        }
    }

    Ok((glyph_order, gdef_categories))
}

fn build_kerning_instance(input: &LayoutInput, location: NormalizedLocation) -> KerningInstance {
    let mut groups: BTreeMap<KernGroup, BTreeSet<GlyphName>> = BTreeMap::new();
    for (group_name, glyphs) in &input.kern_groups_1 {
        let members = glyphs.iter().map(GlyphName::new).collect();
        groups.insert(KernGroup::Side1(SmolStr::new(group_name)), members);
    }
    for (group_name, glyphs) in &input.kern_groups_2 {
        let members = glyphs.iter().map(GlyphName::new).collect();
        groups.insert(KernGroup::Side2(SmolStr::new(group_name)), members);
    }

    let mut kerns: BTreeMap<IrKernPair, OrderedFloat<f64>> = BTreeMap::new();
    for pair in &input.kern_pairs {
        let first = match &pair.first {
            KernSide::Glyph { name } => IrKernSide::Glyph(GlyphName::new(name)),
            KernSide::Group { name } => IrKernSide::Group(KernGroup::Side1(SmolStr::new(name))),
        };
        let second = match &pair.second {
            KernSide::Glyph { name } => IrKernSide::Glyph(GlyphName::new(name)),
            KernSide::Group { name } => IrKernSide::Group(KernGroup::Side2(SmolStr::new(name))),
        };
        kerns.insert((first, second), OrderedFloat(pair.value));
    }

    KerningInstance {
        location,
        kerns,
        groups,
    }
}

fn build_ir_context(input: &LayoutInput) -> Result<FeContext, LayoutError> {
    if input.glyphs.is_empty() {
        return Err(LayoutError::InvalidInput {
            reason: "Glyph list must not be empty".to_string(),
        });
    }
    if input.glyphs[0].name != ".notdef" {
        return Err(LayoutError::InvalidInput {
            reason: format!(
                "First glyph must be '.notdef', found '{}'",
                input.glyphs[0].name
            ),
        });
    }

    let default_location = NormalizedLocation::new();
    let static_metadata = StaticMetadata::new(
        input.units_per_em,
        HashMap::new(),
        Vec::new(),
        Vec::new(),
        HashSet::from([default_location.clone()]),
        None,
        0.0,
        None,
        false,
    )
    .map_err(|e| LayoutError::InvalidInput {
        reason: format!("StaticMetadata: {e}"),
    })?;

    let ir_context = FeContext::new_root(Flags::empty()).copy_for_work(Access::All, Access::All);
    let (glyph_order, gdef_categories) =
        populate_glyphs(&ir_context, &input.glyphs, &default_location)?;

    ir_context.static_metadata.set(static_metadata);
    ir_context.glyph_order.set(glyph_order);
    ir_context.gdef_categories.set(GdefCategories {
        categories: gdef_categories,
    });
    ir_context.kerning_locations.set(KerningLocations {
        locations: BTreeSet::from([default_location.clone()]),
    });
    ir_context
        .kerning_at
        .set(build_kerning_instance(input, default_location));

    let fea = if input.fea_source.is_empty() {
        FeaturesSource::empty()
    } else {
        FeaturesSource::from_string(input.fea_source.clone())
    };
    ir_context.features.set(FeatureSources::single(fea));

    Ok(ir_context)
}

fn run_layout_pipeline(be_context: &BeContext) -> Result<(), BeError> {
    FeatureFirstPassWork::create(0).exec(be_context)?;
    create_mark_work().exec(be_context)?;
    create_gather_ir_kerning_work().exec(be_context)?;

    let all_pairs = be_context.all_kerning_pairs.get();
    let segments = create_kern_segment_work(all_pairs.as_ref());
    if segments.len() > 1 {
        segments.into_par_iter().try_for_each(|w| w.exec(be_context))?;
    } else {
        segments.into_iter().try_for_each(|w| w.exec(be_context))?;
    }

    create_kerns_work().exec(be_context)?;
    FeatureCompilationWork::create().exec(be_context)?;
    Ok(())
}

fn dump_optional_table<T: write_fonts::FontWrite + write_fonts::validate::Validate>(
    tag: &str,
    table: Option<Arc<T>>,
) -> Result<Option<Vec<u8>>, LayoutError> {
    table
        .map(|t| dump_table(t.as_ref()))
        .transpose()
        .map_err(|e| LayoutError::CompilationError {
            reason: format!("Failed to serialize {tag}: {e}"),
        })
}

fn map_backend_error(err: BeError, fea_source: &str) -> Result<LayoutResult, LayoutError> {
    match err {
        BeError::FeaCompileError(compiler_err) => Ok(LayoutResult {
            tables: None,
            diagnostics: convert_compiler_error(&compiler_err, fea_source),
        }),
        BeError::GlyphOrderError(e) => Err(LayoutError::InvalidInput {
            reason: e.to_string(),
        }),
        other => Err(LayoutError::CompilationError {
            reason: other.to_string(),
        }),
    }
}

/// Compile OpenType layout tables (`GSUB`, `GPOS`, `GDEF`) from in-memory single-master font data.
///
/// Generates kerning, mark/mkmk, and cursive positioning via `fontbe` and merges them with
/// `input.fea_source` (respecting `# Automatic Code` insertion markers).
#[uniffi::export]
pub fn compile_layout(input: LayoutInput) -> Result<LayoutResult, LayoutError> {
    let ir_context = build_ir_context(&input)?;
    let be_context = BeContext::new_root(Flags::empty(), None, None, false, &ir_context)
        .copy_for_work(Access::All, Access::All);

    if let Err(err) = run_layout_pipeline(&be_context) {
        return map_backend_error(err, &input.fea_source);
    }

    let gsub = dump_optional_table("GSUB", be_context.gsub.try_get())?;
    let gpos = dump_optional_table("GPOS", be_context.gpos.try_get())?;
    let gdef = dump_optional_table("GDEF", be_context.gdef.try_get())?;

    Ok(LayoutResult {
        tables: Some(LayoutTables { gsub, gpos, gdef }),
        diagnostics: Vec::new(),
    })
}

/// Parse and validate FEA source against a glyph order without building kerning or layout tables.
///
/// Returns both errors and warnings with 1-based line/column spans.
#[uniffi::export]
pub fn validate_fea(
    fea_source: String,
    glyph_order: Vec<String>,
) -> Result<Vec<Diagnostic>, LayoutError> {
    let glyph_map = fea_rs::GlyphMap::new(glyph_order.iter().map(GlyphName::new)).map_err(|e| {
        LayoutError::InvalidInput {
            reason: e.to_string(),
        }
    })?;

    const ROOT_NAME: &str = "memory.fea";
    let source: Arc<str> = Arc::from(fea_source.as_str());
    let resolver = Box::new(move |path: &Path| {
        if path == Path::new(ROOT_NAME) {
            Ok(source.clone())
        } else {
            Err(SourceLoadError::new(
                path.to_path_buf(),
                "includes are not supported in memory validation",
            ))
        }
    });

    let (tree, parse_diags) =
        match fea_rs::parse::parse_root(ROOT_NAME.into(), Some(&glyph_map), resolver) {
            Ok(res) => res,
            Err(err) => {
                return Ok(vec![Diagnostic {
                    severity: Severity::Error,
                    message: err.to_string(),
                    range: None,
                }]);
            }
        };

    let mut diagnostics = convert_diagnostics(&parse_diags, &fea_source);
    if !parse_diags.has_errors() {
        let val_diags = fea_rs::compile::validate::<NopVariationInfo>(&tree, &glyph_map, None);
        diagnostics.extend(convert_diagnostics(&val_diags, &fea_source));
    }

    Ok(diagnostics)
}

/// Get the version of the kotlin-fontc library.
#[uniffi::export]
pub fn fontc_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(name: &str, cp: Option<u32>, width: f64, category: Option<GlyphCategory>) -> GlyphInput {
        GlyphInput {
            name: name.to_string(),
            codepoints: cp.into_iter().collect(),
            width,
            category,
            anchors: Vec::new(),
        }
    }

    #[test]
    fn test_offset_to_position_handles_multiline_and_utf8() {
        let source = "# caf\u{00E9}\nsub A by B;\n";
        let e_acute_start = source.find('\u{00E9}').unwrap();
        let e_acute_end = e_acute_start + '\u{00E9}'.len_utf8();
        let a_start = source.find('A').unwrap();

        // Multi-byte UTF-8 char advances column by 1 character, not 2 bytes
        assert_eq!(offset_to_position(source, e_acute_start), (1, 6));
        assert_eq!(offset_to_position(source, e_acute_end), (1, 7));

        assert_eq!(offset_to_position(source, a_start), (2, 5));
        assert_eq!(offset_to_position(source, a_start + 1), (2, 6));
        assert_eq!(offset_to_position(source, source.len()), (3, 1));
    }

    #[test]
    fn test_compile_multiple_fea_errors_preserve_per_feature_lines() {
        let input = LayoutInput {
            units_per_em: 1000,
            glyphs: vec![
                glyph(".notdef", None, 500.0, None),
                glyph("A", Some('A' as u32), 600.0, Some(GlyphCategory::Base)),
            ],
            kern_groups_1: HashMap::new(),
            kern_groups_2: HashMap::new(),
            kern_pairs: Vec::new(),
            fea_source: concat!(
                "feature liga {\n",
                "    sub missing1 by A;\n",
                "} liga;\n",
                "feature calt {\n",
                "    sub missing2 by A;\n",
                "} calt;\n",
            )
            .to_string(),
        };

        let result = compile_layout(input).expect("FEA errors should return as diagnostics");
        assert!(result.tables.is_none());
        let error_lines: Vec<u32> = result
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .filter_map(|d| d.range.as_ref().map(|r| r.start_line))
            .collect();
        assert_eq!(error_lines, vec![2, 5]);
    }

    #[test]
    fn test_validate_fea_reports_parse_validation_and_include_errors() {
        let order = vec![
            ".notdef".to_string(),
            "f".to_string(),
            "i".to_string(),
            "fi".to_string(),
        ];

        let ok = validate_fea(
            "feature liga {\n    sub f i by fi;\n} liga;\n".to_string(),
            order.clone(),
        )
        .expect("validate_fea should succeed");
        assert!(ok.is_empty());

        let unknown_glyph = validate_fea(
            "feature liga {\n    sub missing by fi;\n} liga;\n".to_string(),
            order.clone(),
        )
        .expect("validate_fea should return diagnostics");
        assert_eq!(unknown_glyph.len(), 1);
        assert_eq!(unknown_glyph[0].severity, Severity::Error);
        assert_eq!(
            unknown_glyph[0].range,
            Some(SourceRange {
                start_line: 2,
                start_column: 9,
                end_line: 2,
                end_column: 16,
            })
        );

        let include_err = validate_fea("include(other.fea);\n".to_string(), order)
            .expect("unsupported include should return diagnostic, not error");
        assert!(!include_err.is_empty());
        assert_eq!(include_err[0].severity, Severity::Error);
    }
}
