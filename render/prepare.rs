//! Works out of the shaders what a page built without naga cannot:
//! `render::shader::Prepared`, as text. Run by the build
//! (`//render:prepared`).

use std::path::PathBuf;

use clap::Parser;

/// Prepare the shaders for a page built without naga.
#[derive(Parser)]
struct Cli {
    /// Where to write what was prepared.
    #[arg(long)]
    out: PathBuf,

    /// The shaders, `<name>.wgsl`: every one of `render::SHADERS`.
    shaders: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    let mut shaders = render::Shaders::default();
    for name in render::SHADERS {
        let path = cli
            .shaders
            .iter()
            .find(|path| path.file_stem().is_some_and(|stem| stem == name))
            .ok_or(format!("no {name}.wgsl among the shaders given"))?;
        shaders.insert(name, std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    // Each shader alone, on every core: naga reads and checks some 300
    // of them, 15 s on one core.
    let variants = render::variants();
    let mut prepared = render::shader::Prepared::default();
    for result in laps::parallel::map(&variants, |_, variant| render::prepare_variant(&shaders, variant)) {
        let (name, counted, shader) = result?;
        prepared.insert(&name, counted, shader);
    }
    std::fs::write(&cli.out, prepared.to_text()).map_err(|e| format!("{}: {e}", cli.out.display()))
}
