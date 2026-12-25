//! A small archive of a day's traces, as adsb.lol's are.

const SEED: u32 = 11;

fn random(n: u32, k: u32, below: u32) -> u32 {
    noise::xxh32(SEED, &[n, k]) % below
}

/// A header and its file.
fn put(tar: &mut Vec<u8>, name: &str, file: &[u8]) {
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[124..136].copy_from_slice(format!("{:011o}\0", file.len()).as_bytes());
    header[156] = if name.ends_with('/') { b'5' } else { b'0' };
    header[257..263].copy_from_slice(b"ustar ");
    header[148..156].copy_from_slice(b"        ");
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    tar.extend(header);
    tar.extend(file);
    tar.resize(tar.len().div_ceil(512) * 512, 0);
}

/// An archive of `folders` folders of traces, and the addresses in it. A
/// file says whose it is, and is 2 to 90 kB long but for a few of 400.
pub fn archive(folders: u32, files: u32) -> (Vec<u8>, Vec<String>) {
    let (mut tar, mut all) = (Vec::new(), Vec::new());
    put(&mut tar, "./", b"");
    for n in 0..20 {
        put(&mut tar, &format!("./heatmap/{n:02}.bin.ttf"), &vec![n as u8; 150_000]);
    }
    put(&mut tar, "./traces/", b"");
    let mut order: Vec<u32> = (0..folders).collect();
    order.sort_by_key(|&f| random(f, 0, u32::MAX));
    for folder in order {
        put(&mut tar, &format!("./traces/{folder:02x}/"), b"");
        for file in 0..files {
            let n = folder * files + file;
            let icao = format!("{}{:04x}{folder:02x}", if n % 9 == 0 { "~" } else { "" }, random(n, 1, 65_536));
            if all.contains(&icao) {
                continue;
            }
            let mut bytes = icao.clone().into_bytes();
            bytes.resize(if n % 97 == 0 { 400_000 } else { 2_000 + random(n, 2, 88_000) as usize }, 0x55);
            put(&mut tar, &format!("./traces/{folder:02x}/trace_full_{icao}.json"), &bytes);
            all.push(icao);
        }
    }
    put(&mut tar, "./acas/acas.csv", b"none");
    tar.resize(tar.len() + 10_240, 0);
    (tar, all)
}
