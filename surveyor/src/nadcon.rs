//! NADCON5 point-registered, biquadratic horizontal offsets in arcseconds.
use std::{collections::HashMap, fs::File, io::BufReader, path::Path};
use tiff::decoder::{Decoder, DecodingResult};

pub struct Adjustment {
    grid: source::Grid,
    samples: usize,
    decoder: Decoder<BufReader<File>>,
    chunks: HashMap<u32, Vec<f32>>,
}

impl Adjustment {
    pub fn open(path: &Path) -> Result<Self, String> {
        let grid = source::open(path)?;
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut decoder = Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let samples = usize::from(decoder.colortype().map_err(|e| e.to_string())?.num_samples());
        if samples < 2 { return Err("NADCON5 grid lacks horizontal offsets".into()); }
        Ok(Self {
            samples,
            grid,
            decoder,
            chunks: HashMap::new(),
        })
    }

    /// Convert the common lidar reader's provisional 2011 position back to
    /// NSRS2007, shift it horizontally, then apply GEOID18 at the new point.
    pub fn correct_lidar(&mut self, g: geodesy::Geodetic, geoid: &source::Source) -> Result<geodesy::Geodetic,String> {
        let raw=geodesy::wgs84_to_nad83(g);
        let (lat,lon)=(raw.lat.to_degrees(),raw.lon.to_degrees());
        let navd88=raw.height-geoid.at(lat,lon).ok_or("outside GEOID18")?;
        let (lat,lon)=self.horizontal(lat,lon)?;
        Ok(geodesy::nad83_to_wgs84(geodesy::Geodetic::from_degrees(lat,lon,navd88+geoid.at(lat,lon).ok_or("outside GEOID18")?)))
    }

    pub fn horizontal(&mut self, lat: f64, lon: f64) -> Result<(f64, f64), String> {
        let (x, y) = self.grid.fractional(lat, lon);
        let (col, row) = (x.round() as i32, y.round() as i32);
        let (cw, ch) = self.decoder.chunk_dimensions();
        let weights = |t: f64| [0.5 * t * (t - 1.), 1. - t * t, 0.5 * t * (t + 1.)];
        let mut offset = [0.; 2];
        for (j, wy) in weights(y - row as f64).into_iter().enumerate() {
            for (i, wx) in weights(x - col as f64).into_iter().enumerate() {
                let (x, y) = (col + i as i32 - 1, row + j as i32 - 1);
                if x < 0 || y < 0 || x as usize >= self.grid.width || y as usize >= self.grid.height
                {
                    return Err("outside NADCON5 coverage".into());
                }
                let (x, y) = (x as u32, y as u32);
                let id = (y / ch) * (self.grid.width as u32).div_ceil(cw) + x / cw;
                let stride = self.decoder.chunk_data_dimensions(id).0;
                if let std::collections::hash_map::Entry::Vacant(e) = self.chunks.entry(id) {
                    let DecodingResult::F32(values) =
                        self.decoder.read_chunk(id).map_err(|e| e.to_string())?
                    else {
                        return Err("expected floating point NADCON5".into());
                    };
                    e.insert(values);
                }
                let k = self.samples * ((y % ch) * stride + x % cw) as usize;
                for band in 0..2 {
                    offset[band] += wy * wx * self.chunks[&id][k + band] as f64;
                }
            }
        }
        Ok((lat + offset[0] / 3600., lon + offset[1] / 3600.))
    }
}
