//! The clouds' noise textures are what they were: their SHA-256, and
//! the file's texels are the crate's.

use sha2::{Digest, Sha256};

/// The SHA-256 of assets/clouds/noise.bin.
const PINNED: &str = "3ad133a893b3fe7384af1890fc3dfaa8540b8a42fee779a025fb041ec39e9898";

#[test]
fn the_noise_is_pinned() {
    let path = std::env::var("CLOUD_NOISE").expect("CLOUD_NOISE is set by the build");
    let bytes = std::fs::read(&path).expect("the file");
    let digest: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(digest, PINNED, "the clouds' noise has changed: look at it, then pin the new digest");
    // And it decodes, its texels the crate's.
    let tables = clouds::tables::Tables::decode(&bytes).expect("the file decodes");
    for at in [[0u32, 0, 0], [17, 99, 3], [127, 127, 127]] {
        let want = clouds::tables::low_texel(at).map(|v| (v * 255.0).round() as u8);
        assert_eq!(tables.low[((at[2] * 128 + at[1]) * 128 + at[0]) as usize], want);
    }
}

/// What the site ships, packed (`packed`), unpacks to the very file.
#[test]
fn the_packed_noise_is_the_noise() {
    let read = |name: &str| std::fs::read(std::env::var(name).expect("set by the build")).expect("the file");
    let (bytes, packed) = (read("CLOUD_NOISE"), read("CLOUD_NOISE_PACKED"));
    assert_eq!(packed::unpack(&packed).expect("it unpacks"), bytes);
    println!("clouds' noise: {} bytes, {} packed", bytes.len(), packed.len());
}
