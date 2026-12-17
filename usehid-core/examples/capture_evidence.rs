//! Create a minimal, local evidence bundle for desktop bug reports.
//!
//! Capture scope and a new output directory are always explicit. Nothing is
//! uploaded, and window titles or accessibility contents are never collected.

#[cfg(all(test, feature = "desktop-acceptance"))]
mod support;

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use usehid::{CaptureMetadata, DisplayInfo, LogicalRect};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CaptureScope {
    Display { id: String },
    Region { bounds: LogicalRect },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    png_file: String,
    scope: CaptureScope,
    displays: Vec<DisplayInfo>,
    capture: CaptureMetadata,
}

fn write_evidence(scope: &CaptureScope, output_dir: &Path) -> AnyResult<Manifest> {
    if std::fs::symlink_metadata(output_dir).is_ok() {
        return Err(format!("output directory already exists: {}", output_dir.display()).into());
    }
    if let CaptureScope::Region { bounds } = scope {
        if bounds.width == 0 || bounds.height == 0 {
            return Err("capture region dimensions must be greater than zero".into());
        }
    }

    let displays = usehid::displays()?;
    let captured = match scope {
        CaptureScope::Display { id } => usehid::capture(Some(id))?,
        CaptureScope::Region { bounds } => {
            usehid::capture_region(bounds.x, bounds.y, bounds.width, bounds.height)?
        }
    };
    let manifest = Manifest {
        schema_version: 1,
        png_file: "capture.png".into(),
        scope: scope.clone(),
        displays,
        capture: captured.metadata,
    };

    std::fs::create_dir(output_dir)?;
    std::fs::File::create_new(output_dir.join(&manifest.png_file))?.write_all(&captured.png)?;
    let mut encoded = serde_json::to_vec_pretty(&manifest)?;
    encoded.push(b'\n');
    std::fs::File::create_new(output_dir.join("manifest.json"))?.write_all(&encoded)?;
    Ok(manifest)
}

fn parse_args(args: &[String]) -> AnyResult<(CaptureScope, PathBuf)> {
    let mut display = None;
    let mut region = None;
    let mut output_dir = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--display" => {
                index += 1;
                display = Some(args.get(index).ok_or("missing --display value")?.clone());
            }
            "--region" => {
                let values = args
                    .get(index + 1..index + 5)
                    .ok_or("--region requires X Y WIDTH HEIGHT")?;
                region = Some(LogicalRect {
                    x: values[0].parse()?,
                    y: values[1].parse()?,
                    width: values[2].parse()?,
                    height: values[3].parse()?,
                });
                index += 4;
            }
            "--output-dir" => {
                index += 1;
                output_dir = Some(PathBuf::from(
                    args.get(index).ok_or("missing --output-dir path")?,
                ));
            }
            _ => return Err(format!("unknown argument: {}", args[index]).into()),
        }
        index += 1;
    }
    let scope = match (display, region) {
        (Some(id), None) => CaptureScope::Display { id },
        (None, Some(bounds)) => CaptureScope::Region { bounds },
        _ => return Err("select exactly one of --display or --region".into()),
    };
    Ok((
        scope,
        output_dir.ok_or("capture_evidence requires --output-dir")?,
    ))
}

fn main() -> AnyResult<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let (scope, output_dir) = parse_args(&args)?;
    let manifest = write_evidence(&scope, &output_dir)?;
    println!("wrote {}", output_dir.join(&manifest.png_file).display());
    println!("wrote {}", output_dir.join("manifest.json").display());
    println!(
        "capture bounds={:?} pixels={}x{}; no files were uploaded",
        manifest.capture.bounds, manifest.capture.pixel_width, manifest.capture.pixel_height
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_require_one_explicit_scope_and_output() {
        let args = vec![
            "--region".into(),
            "-100".into(),
            "20".into(),
            "640".into(),
            "480".into(),
            "--output-dir".into(),
            "evidence".into(),
        ];
        let (scope, output) = parse_args(&args).unwrap();
        assert_eq!(
            scope,
            CaptureScope::Region {
                bounds: LogicalRect {
                    x: -100,
                    y: 20,
                    width: 640,
                    height: 480,
                }
            }
        );
        assert_eq!(output, PathBuf::from("evidence"));
        let both = vec![
            "--display".into(),
            "1".into(),
            "--region".into(),
            "0".into(),
            "0".into(),
            "10".into(),
            "10".into(),
            "--output-dir".into(),
            "evidence".into(),
        ];
        assert!(parse_args(&both).is_err());
    }

    #[cfg(feature = "desktop-acceptance")]
    #[test]
    #[ignore = "requires explicit authorization and an interactive test-owned fixture"]
    fn test_owned_fixture_region_evidence() -> AnyResult<()> {
        let fixture = support::fixture::Fixture::spawn("capture-evidence")?;
        let mut agent = usehid::AgentHID::new();
        let snapshot = support::observe_windows(&mut agent)?;
        let window = snapshot
            .windows
            .iter()
            .find(|window| window.title == fixture.title)
            .ok_or("owned fixture was not found")?;
        let bounds = LogicalRect {
            x: window.bounds.x + 32,
            y: window.bounds.y + 32,
            width: 32,
            height: 32,
        };
        let scope = CaptureScope::Region { bounds };
        let output = fixture.directory().join("evidence");
        let manifest = write_evidence(&scope, &output)?;
        assert_eq!(manifest.capture.bounds, bounds);
        assert!(manifest.capture.pixel_width > 0);
        assert!(manifest.capture.pixel_height > 0);

        let saved: Manifest =
            serde_json::from_slice(&std::fs::read(output.join("manifest.json"))?)?;
        assert_eq!(saved, manifest);
        let decoder = png::Decoder::new(std::fs::File::open(output.join("capture.png"))?);
        let reader = decoder.read_info()?;
        assert_eq!(reader.info().width, manifest.capture.pixel_width);
        assert_eq!(reader.info().height, manifest.capture.pixel_height);
        assert!(write_evidence(&scope, &output).is_err());
        Ok(())
    }
}
