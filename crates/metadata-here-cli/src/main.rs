use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use metadata_here::{
    AiVerdict, Category, CleanOptions, CleanReport, Engine, FileFormat, FileInspection, OutputTarget, SanitizeOptions, Status,
};
use sha2::{Digest, Sha256};

#[derive(Parser)]
#[command(name = "metadata", version, about = "Detect and remove hidden file metadata. Everything stays on this device.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the metadata files carry. Folders are searched recursively.
    Inspect {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Write cleaned copies and verify them with a second read.
    Clean(CleanArgs),
    /// Check that a report is signed and, optionally, that it matches a file.
    Verify {
        report: PathBuf,
        /// The cleaned file the report describes.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// List supported formats, optional tools and this device's public key.
    Info,
}

#[derive(Args)]
struct CleanArgs {
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// Replace the originals instead of writing copies.
    #[arg(long, conflicts_with = "out_dir")]
    in_place: bool,
    /// Write cleaned copies into this folder.
    #[arg(long)]
    out_dir: Option<PathBuf>,
    /// Name suffix for copies written beside the original.
    #[arg(long, default_value = "clean")]
    suffix: String,
    /// Keep embedded ICC color profiles.
    #[arg(long)]
    keep_color_profile: bool,
    /// Also remove the orientation flag.
    #[arg(long)]
    drop_orientation: bool,
    /// Write a JSON report for every cleaned file into this folder.
    #[arg(long)]
    reports: Option<PathBuf>,
    /// Do not sign reports.
    #[arg(long)]
    no_sign: bool,
    /// Print machine-readable JSON.
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<bool> {
    match cli.command {
        Command::Inspect { paths, json } => inspect(&engine()?, &paths, json),
        Command::Clean(args) => clean(&engine()?, args),
        Command::Verify { report, file } => verify(&report, file.as_deref()),
        Command::Info => info(&engine()?),
    }
}

fn engine() -> Result<Engine> {
    metadata_here::default_engine().context("could not start the engine")
}

fn inspect(engine: &Engine, paths: &[PathBuf], json: bool) -> Result<bool> {
    let files = metadata_here::expand_paths(paths);
    let results = engine.inspect_all(&files, |_, _| {});
    if json {
        let values: Vec<_> = results
            .iter()
            .map(|(path, result)| match result {
                Ok(inspection) => serde_json::to_value(inspection).expect("inspections serialize"),
                Err(error) => serde_json::json!({ "path": path, "error": error.to_string() }),
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&values)?);
    } else {
        for (path, result) in &results {
            match result {
                Ok(inspection) => print_inspection(inspection),
                Err(error) => println!("{}  {error}\n", path.display()),
            }
        }
    }
    Ok(results.iter().all(|(_, r)| r.is_ok()))
}

fn print_inspection(inspection: &FileInspection) {
    println!(
        "{}  {}  {} fields  AI: {}",
        inspection.path.display(),
        inspection.format,
        inspection.entries.len(),
        ai_label(inspection.ai.verdict)
    );
    for category in Category::ALL {
        let entries: Vec<_> = inspection.entries.iter().filter(|e| e.category == category).collect();
        if entries.is_empty() {
            continue;
        }
        println!("  {}", category.label());
        for entry in entries {
            println!("    {:<36} {}", entry.key(), entry.value);
        }
    }
    println!();
}

fn ai_label(verdict: AiVerdict) -> &'static str {
    match verdict {
        AiVerdict::Generated => "declared as generated",
        AiVerdict::Edited => "declared as edited with AI",
        AiVerdict::NotDeclared => "not declared",
    }
}

fn clean(engine: &Engine, args: CleanArgs) -> Result<bool> {
    let output = match (args.in_place, args.out_dir) {
        (true, _) => OutputTarget::InPlace,
        (false, Some(dir)) => OutputTarget::Directory(dir),
        (false, None) => OutputTarget::Beside { suffix: args.suffix },
    };
    let options = CleanOptions {
        output,
        sanitize: SanitizeOptions { keep_color_profile: args.keep_color_profile, keep_orientation: !args.drop_orientation },
        sign: !args.no_sign,
    };
    if let Some(dir) = &args.reports {
        fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
    }

    let files = metadata_here::expand_paths(&args.paths);
    let stdout = Mutex::new(std::io::stdout());
    let results = engine.clean_all(&files, &options, |path, result| {
        if !args.json {
            let mut out = stdout.lock().expect("stdout lock");
            let _ = writeln!(out, "{}", clean_line(path, result));
        }
    });

    for report in results.iter().filter_map(|(_, r)| r.as_ref().ok()) {
        if let Some(dir) = &args.reports {
            let path = dir.join(format!("{}.report.json", report.output.name));
            fs::write(&path, report.to_json()).with_context(|| format!("could not write {}", path.display()))?;
        }
    }
    if args.json {
        let values: Vec<_> = results
            .iter()
            .map(|(path, result)| match result {
                Ok(report) => serde_json::to_value(report).expect("reports serialize"),
                Err(error) => serde_json::json!({ "path": path, "error": error.to_string() }),
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&values)?);
    }
    Ok(results.iter().all(|(_, r)| r.is_ok()))
}

fn clean_line(path: &Path, result: &metadata_here::Result<CleanReport>) -> String {
    match result {
        Ok(report) => {
            let status = match report.status {
                Status::Passed => "passed ",
                Status::Partial => "partial",
            };
            format!(
                "{status}  {} -> {}  removed {}, remaining {}",
                path.display(),
                report.output.name,
                report.removed.len(),
                report.remaining.len()
            )
        }
        Err(error) => format!("failed   {}  {error}", path.display()),
    }
}

fn verify(report_path: &Path, file: Option<&Path>) -> Result<bool> {
    let text = fs::read_to_string(report_path).with_context(|| format!("could not read {}", report_path.display()))?;
    let report: CleanReport = serde_json::from_str(&text).context("not a metadata report")?;
    let signed = report.verify_signature()?;
    match &report.signature {
        Some(signature) if signed => println!("signature  valid, key {}", signature.public_key),
        Some(_) => println!("signature  INVALID: the report was changed after signing"),
        None => println!("signature  missing"),
    }
    let mut matches = true;
    if let Some(file) = file {
        let bytes = fs::read(file).with_context(|| format!("could not read {}", file.display()))?;
        matches = hex::encode(Sha256::digest(&bytes)) == report.output.sha256;
        println!("file       {}", if matches { "matches the report" } else { "does NOT match the report" });
    }
    Ok(signed && matches)
}

fn info(engine: &Engine) -> Result<bool> {
    let supported = engine.supported_formats();
    let names: Vec<&str> = FileFormat::ALL.iter().filter(|f| supported.contains(f)).map(|f| f.name()).collect();
    println!("formats    {}", if names.is_empty() { "none".into() } else { names.join(", ") });
    let tool = |path: &Option<PathBuf>| path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "not found".into());
    println!("exiftool   {}", tool(&engine.tools().exiftool));
    println!("ffmpeg     {}", tool(&engine.tools().ffmpeg));
    println!("public key {}", engine.public_key().unwrap_or_else(|| "none".into()));
    Ok(true)
}
