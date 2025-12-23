use std::path::Path;

/// Source format for font compilation
#[derive(Debug, Clone, uniffi::Enum)]
pub enum SourceFormat {
    Glyphs,
    Ufo,
    Designspace,
}

/// Options for font compilation
#[derive(Debug, Clone, uniffi::Record)]
pub struct CompileOptions {
    /// Build static font instances
    pub build_static: bool,
    /// Build variable font
    pub build_variable: bool,
    /// Specific instances to build (None = all)
    pub instances: Option<Vec<String>>,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            build_static: true,
            build_variable: false,
            instances: None,
        }
    }
}

/// A compiled font file
#[derive(Debug, Clone, uniffi::Record)]
pub struct CompiledFont {
    /// Full path to the written file
    pub path: String,
    /// Font name (e.g., "MyFont-Bold.otf")
    pub name: String,
}

/// Warning from compilation
#[derive(Debug, Clone, uniffi::Record)]
pub struct CompileWarning {
    pub message: String,
}

/// Result of font compilation
#[derive(Debug, Clone, uniffi::Record)]
pub struct FontCompilationResult {
    /// List of compiled font files
    pub fonts: Vec<CompiledFont>,
    /// Warnings generated during compilation
    pub warnings: Vec<CompileWarning>,
}

/// Errors that can occur during font compilation
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CompileError {
    #[error("Parse error: {reason}")]
    ParseError { reason: String },
    #[error("Validation error: {reason}")]
    ValidationError { reason: String },
    #[error("Compilation error: {reason}")]
    CompilationError { reason: String },
    #[error("I/O error: {reason}")]
    IoError { reason: String },
}

/// Compile a font from source
///
/// # Arguments
/// * `source` - The font source content (e.g., .glyphs format string)
/// * `format` - The source format
/// * `output_dir` - Directory to write compiled fonts
/// * `options` - Compilation options
///
/// # Returns
/// Result containing compiled font paths or an error
#[uniffi::export]
pub fn compile_font(
    source: String,
    format: SourceFormat,
    output_dir: String,
    _options: CompileOptions,
) -> Result<FontCompilationResult, CompileError> {
    // For Glyphs format, we can compile directly from memory
    if matches!(format, SourceFormat::Glyphs) {
        return compile_glyphs_from_memory(source, output_dir);
    }

    // For other formats, we need to write to a temp file first
    let temp_dir = std::env::temp_dir();
    let source_filename = match format {
        SourceFormat::Glyphs => unreachable!(),
        SourceFormat::Ufo => "temp_font.ufo",
        SourceFormat::Designspace => "temp_font.designspace",
    };
    let source_path = temp_dir.join(source_filename);

    // Write source to temp file
    std::fs::write(&source_path, &source).map_err(|e| CompileError::IoError {
        reason: format!("Failed to write source file: {}", e),
    })?;

    // Compile using fontc
    compile_font_from_path(
        source_path.to_string_lossy().to_string(),
        output_dir,
    )
}

/// Compile a .glyphs font from memory
fn compile_glyphs_from_memory(
    source: String,
    output_dir: String,
) -> Result<FontCompilationResult, CompileError> {
    // Create output directory if it doesn't exist
    let output_path = Path::new(&output_dir);
    std::fs::create_dir_all(output_path).map_err(|e| CompileError::IoError {
        reason: format!("Failed to create output directory: {}", e),
    })?;

    // Create fontc Input from memory
    let input = fontc::Input::from_glyphs(source);

    // Create source
    let ir_source = input.create_source().map_err(|e| CompileError::ParseError {
        reason: format!("Failed to parse Glyphs source: {}", e),
    })?;

    // Use a default name for in-memory compilation
    let output_file = output_path.join("font.ttf");

    // Set up options
    let fontc_options = fontc::Options {
        output_file: Some(output_file.clone()),
        ..Default::default()
    };

    // Generate the font
    let font_bytes = fontc::generate_font(ir_source, fontc_options).map_err(|e| {
        CompileError::CompilationError {
            reason: format!("Compilation failed: {}", e),
        }
    })?;

    // Write the font file
    std::fs::write(&output_file, &font_bytes).map_err(|e| CompileError::IoError {
        reason: format!("Failed to write output file: {}", e),
    })?;

    Ok(FontCompilationResult {
        fonts: vec![CompiledFont {
            path: output_file.to_string_lossy().to_string(),
            name: output_file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        }],
        warnings: vec![],
    })
}

/// Compile a font from a file path
///
/// # Arguments
/// * `source_path` - Path to the font source file
/// * `output_dir` - Directory to write compiled fonts
///
/// # Returns
/// Result containing compiled font paths or an error
#[uniffi::export]
pub fn compile_font_from_path(
    source_path: String,
    output_dir: String,
) -> Result<FontCompilationResult, CompileError> {
    let path = Path::new(&source_path);

    // Validate source exists
    if !path.exists() {
        return Err(CompileError::IoError {
            reason: format!("Source file not found: {}", source_path),
        });
    }

    // Create output directory if it doesn't exist
    let output_path = Path::new(&output_dir);
    std::fs::create_dir_all(output_path).map_err(|e| CompileError::IoError {
        reason: format!("Failed to create output directory: {}", e),
    })?;

    // Create fontc Input
    let input = fontc::Input::new(path).map_err(|e| CompileError::ParseError {
        reason: format!("Failed to parse source: {}", e),
    })?;

    // Create source
    let source = input.create_source().map_err(|e| CompileError::ParseError {
        reason: format!("Failed to create source: {}", e),
    })?;

    // Determine output filename
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let output_file = output_path.join(format!("{}.ttf", stem));

    // Set up options
    let fontc_options = fontc::Options {
        output_file: Some(output_file.clone()),
        ..Default::default()
    };

    // Generate the font
    let font_bytes = fontc::generate_font(source, fontc_options).map_err(|e| {
        CompileError::CompilationError {
            reason: format!("Compilation failed: {}", e),
        }
    })?;

    // Write the font file
    std::fs::write(&output_file, &font_bytes).map_err(|e| CompileError::IoError {
        reason: format!("Failed to write output file: {}", e),
    })?;

    Ok(FontCompilationResult {
        fonts: vec![CompiledFont {
            path: output_file.to_string_lossy().to_string(),
            name: output_file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        }],
        warnings: vec![],
    })
}

/// Get the version of the fontc library
#[uniffi::export]
pub fn fontc_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

// Generate the UniFFI scaffolding
uniffi::setup_scaffolding!();
