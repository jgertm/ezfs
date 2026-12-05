//! Packs a texel file for the wire (`packed`), and unpacks what it
//! wrote to check that it is the file's bytes again.

use clap::Parser;

#[derive(Parser)]
#[command(about = "Packs a texel file for the wire (the packed crate)")]
struct Args {
    /// The file.
    #[arg(long)]
    input: std::path::PathBuf,
    /// Where to write it packed.
    #[arg(long)]
    out: std::path::PathBuf,
    /// Bytes at the start kept as they are.
    #[arg(long, default_value_t = 0)]
    prefix: usize,
    /// The blocks after them, in order: WxHxDxC, or WxHxDxC*N for N alike.
    #[arg(long = "block")]
    blocks: Vec<String>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let mut blocks = Vec::new();
    for text in &args.blocks {
        let (block, count) = match text.split_once('*') {
            Some((block, count)) => (block, count.parse::<usize>().map_err(|_| format!("{text}: not WxHxDxC*N"))?),
            None => (text.as_str(), 1),
        };
        blocks.extend(std::iter::repeat_n(packed::Block::parse(block)?, count));
    }
    let bytes = std::fs::read(&args.input).map_err(|e| format!("{}: {e}", args.input.display()))?;
    let out = packed::pack(&bytes, args.prefix, &blocks)?;
    if packed::unpack(&out)? != bytes {
        return Err("the packed file does not unpack to the file".into());
    }
    std::fs::write(&args.out, &out).map_err(|e| format!("{}: {e}", args.out.display()))
}
