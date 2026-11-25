//! Builds `assets/sky/atmosphere.json`, the coefficients the renderer's
//! atmosphere is drawn with, from published spectra: see
//! `sky::atmosphere`.

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
#[command(about = "Works out the atmosphere's coefficients from published spectra")]
struct Args {
    /// The TSIS-1 Hybrid Solar Reference Spectrum, LISIRD's CSV.
    #[arg(long)]
    sun: PathBuf,
    /// The CIE 1931 2° colour-matching functions, CSV.
    #[arg(long)]
    cie: PathBuf,
    /// Ozone cross-sections of Serdyuchenko and Gorshelev.
    #[arg(long)]
    ozone: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let read = |p: &PathBuf| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let sun = sky::atmosphere::read_tsis(&read(&args.sun)?)?;
    let cie = sky::atmosphere::read_cie(&read(&args.cie)?)?;
    let ozone = sky::atmosphere::read_ozone(&read(&args.ozone)?)?;
    let atmosphere = sky::atmosphere::atmosphere(&sun, &cie, &ozone, sky::atmosphere::CLEAR_DAY);
    let json = serde_json::to_string_pretty(&atmosphere).map_err(|e| e.to_string())?;
    std::fs::write(&args.out, json + "\n").map_err(|e| format!("{}: {e}", args.out.display()))?;
    Ok(())
}
