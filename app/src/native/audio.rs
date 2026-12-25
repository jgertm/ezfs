//! Native output: the same listener model and synthesiser as the worklet.
//! The UI computes voices; the callback only takes a nonblocking snapshot
//! and renders bounded stack buffers. PulseAudio follows SteamOS's default
//! route (including PipeWire's Pulse server); CoreAudio does so on macOS.

use crate::platform::Window;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Default)]
struct Target {
    voices: sound::Voices,
    other: sound::Other,
    volume: f64,
}

pub struct Audio {
    // Dropping the stream stops its callback before the shared state goes.
    _stream: Option<cpal::Stream>,
    target: Arc<Mutex<Target>>,
    aircraft: sound::Aircraft,
    other: sound::Other,
    /// Its level outside and in the cockpit (`session::sound::Table::gains`).
    gains: [f64; 2],
    volume: f64,
    /// Sound asked for (`sound=off` not), and muted (J, the menu).
    enabled: bool,
    muted: bool,
    /// What a film takes the sound from, with no device (`listen`).
    film: Option<sound::Ears>,
}

/// Samples a second of a film's sound.
pub const FILM_RATE: u32 = 48_000;

impl Audio {
    pub fn new(_: &Window, enabled: bool, volume: f64) -> Audio {
        Self::start(enabled, volume)
    }

    fn start(enabled: bool, volume: f64) -> Audio {
        let target = Arc::new(Mutex::new(Target::default()));
        let stream = enabled.then(|| open(target.clone())).transpose().unwrap_or_else(|e| {
            eprintln!("Sound unavailable: {e}");
            None
        });
        Audio { _stream: stream, target, aircraft: sound::Aircraft::from_words(&[0.0; sound::AIRCRAFT_WORDS]), other: sound::Other::default(), gains: [1.0; 2], volume, enabled, muted: false, film: None }
    }

    pub fn set_aircraft(&mut self, ac: &sim::Aircraft, flight_json: &str) {
        (self.aircraft, self.gains) = match session::sound::table(flight_json) {
            Ok(Some(table)) => (session::sound::aircraft(ac, &table), table.gains()),
            _ => (sound::Aircraft::from_words(&[0.0; sound::AIRCRAFT_WORDS]), [1.0; 2]),
        };
    }

    /// Mutes or unmutes; with `sound=off`, opens the output first.
    pub fn toggle_mute(&mut self) {
        if self.enabled {
            self.muted = !self.muted;
        } else {
            self.enabled = true;
            self._stream = open(self.target.clone()).map_err(|e| eprintln!("Sound unavailable: {e}")).ok();
        }
    }

    /// Whether the sound is on: the settings' `sound`.
    pub fn on(&self) -> bool {
        self.enabled && !self.muted
    }

    /// Only a browser refuses to sound.
    pub fn refused(&self) -> bool {
        false
    }

    pub fn frame(&mut self, inputs: &sound::Inputs, other: Option<&(sound::Inputs, f64)>, gain: f64, paused: bool) {
        if self._stream.is_none() && self.film.is_none() { return; }
        let target = Target { other: self.passing(other), ..self.instant(inputs, gain, paused) };
        if let Ok(mut shared) = self.target.lock() { *shared = target; }
    }

    /// The next `samples` of a film's sound, 1 at full scale, as the voices
    /// of the last frame have it.
    pub fn listen(&mut self, samples: usize) -> Vec<f32> {
        let target = self.target.lock().map(|target| *target).unwrap_or_default();
        let ears = self.film.get_or_insert_with(|| sound::Ears::new(f64::from(FILM_RATE)));
        let mut out = vec![0.0; samples];
        ears.render(&target.voices, &target.other, target.volume, &mut out);
        out
    }

    /// Another aircraft near this one. What has passed is faded out with
    /// the voices it had.
    fn passing(&mut self, other: Option<&(sound::Inputs, f64)>) -> sound::Other {
        self.other = match other {
            Some(&(inputs, level)) => sound::Other { voices: sound::mixed(&self.aircraft, &inputs), level },
            None => sound::Other { level: 0.0, ..self.other },
        };
        self.other
    }

    fn instant(&self, inputs: &sound::Inputs, gain: f64, paused: bool) -> Target {
        let gain = gain * self.gains[inputs.inside as usize];
        Target {
            voices: sound::mixed(&self.aircraft, &inputs.at_gain(gain)),
            other: self.other,
            volume: if self.muted || paused { 0.0 } else { self.volume * gain },
        }
    }
}

fn open(target: Arc<Mutex<Target>>) -> Result<cpal::Stream, Box<dyn std::error::Error>> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no default output device")?;
    let config = device.default_output_config()?;
    if config.channels() == 0 || config.sample_rate() == 0 { return Err("invalid output configuration".into()); }
    use cpal::SampleFormat::*;
    let stream = match config.sample_format() {
        F32 => stream::<f32>(&device, config, target),
        F64 => stream::<f64>(&device, config, target),
        I8 => stream::<i8>(&device, config, target),
        I16 => stream::<i16>(&device, config, target),
        I24 => stream::<cpal::I24>(&device, config, target),
        I32 => stream::<i32>(&device, config, target),
        I64 => stream::<i64>(&device, config, target),
        U8 => stream::<u8>(&device, config, target),
        U16 => stream::<u16>(&device, config, target),
        U32 => stream::<u32>(&device, config, target),
        U64 => stream::<u64>(&device, config, target),
        _ => return Err("unsupported output sample format".into()),
    }?;
    stream.play()?;
    Ok(stream)
}

struct Renderer {
    shared: Arc<Mutex<Target>>,
    target: Target,
    ears: sound::Ears,
    channels: usize,
}

impl Renderer {
    fn new(rate: u32, channels: u16, shared: Arc<Mutex<Target>>) -> Self {
        Self { shared, target: Target::default(), ears: sound::Ears::new(rate as f64), channels: channels as usize }
    }

    fn render<T: cpal::Sample + cpal::FromSample<f32>>(&mut self, out: &mut [T]) {
        if let Ok(target) = self.shared.try_lock() { self.target = *target; }
        let mut mono = [0.0; 256];
        for block in out.chunks_mut(mono.len() * self.channels) {
            let frames = block.len().div_ceil(self.channels);
            self.ears.render(&self.target.voices, &self.target.other, self.target.volume, &mut mono[..frames]);
            for (frame, &sample) in block.chunks_mut(self.channels).zip(&mono) {
                frame.fill(T::from_sample(sample));
            }
        }
    }
}

fn stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device, config: cpal::SupportedStreamConfig, shared: Arc<Mutex<Target>>,
) -> Result<cpal::Stream, cpal::Error> {
    // PulseAudio's server default can buffer seconds. Request a short
    // block within the device's advertised range so controls stay timely.
    let buffer = match config.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => cpal::BufferSize::Fixed(512u32.clamp(*min, *max)),
        cpal::SupportedBufferSize::Unknown => cpal::BufferSize::Default,
    };
    let mut config: cpal::StreamConfig = config.into();
    config.buffer_size = buffer;
    let mut renderer = Renderer::new(config.sample_rate, config.channels, shared);
    // No logging or allocation in the error callback, either. A device
    // lost during flight leaves the program running silently.
    device.build_output_stream(config, move |out: &mut [T], _| renderer.render(out), |_| {}, None)
}

#[cfg(test)]
fn tone() -> sound::Voices {
    let mut v = sound::Voices::default();
    v.whines[0] = sound::model::Whine { frequency: 440.0, level: 1.0 };
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_preserve_volume_across_pause_and_mute() {
        let mut audio = Audio::new(&Window, false, 0.37);
        let inputs = sound::Inputs::default();
        assert!(audio._stream.is_none());
        assert!(!audio.on());
        assert_eq!(audio.instant(&inputs, 1.0, false).volume, 0.37);
        assert_eq!(audio.instant(&inputs, 1.0, true).volume, 0.0);
        // With `sound=off`, J turns it on (opening the output, where
        // there is one), and then mutes and unmutes it.
        audio.toggle_mute();
        assert!(audio.on());
        assert_eq!(audio.instant(&inputs, 1.0, false).volume, 0.37);
        audio.toggle_mute();
        assert!(!audio.on());
        assert_eq!(audio.instant(&inputs, 1.0, false).volume, 0.0);
        audio.toggle_mute();
        assert_eq!(audio.instant(&inputs, 1.0, false).volume, 0.37);
    }

    #[test]
    fn aircraft_uses_the_shared_parameters_and_missing_table_is_silent() {
        let text = std::fs::read_to_string(std::env::var("C172").unwrap()).unwrap();
        let ac = sim::Aircraft::from_json(&text).unwrap();
        let mut audio = Audio::start(false, 1.0);
        audio.set_aircraft(&ac, &text);
        let expected = session::sound::aircraft(&ac, &session::sound::table(&text).unwrap().unwrap());
        assert_eq!(audio.aircraft, expected);
        // Turned up as its table says, for where the listener is.
        for inside in [false, true] {
            let heard = audio.instant(&sound::Inputs { inside, ..Default::default() }, 1.0, false).volume;
            assert!(heard > 3.0 && heard == session::sound::table(&text).unwrap().unwrap().gains()[inside as usize]);
        }
        audio.set_aircraft(&ac, "{}");
        assert_eq!(audio.aircraft, sound::Aircraft::from_words(&[0.0; sound::AIRCRAFT_WORDS]));
        audio.frame(&sound::Inputs::default(), None, 1.0, false);
        assert_eq!(audio.target.lock().unwrap().volume, 0.0);
    }

    #[test]
    fn a_film_hears_what_is_heard_without_a_device() {
        let mut audio = Audio::new(&Window, false, 0.5);
        assert_eq!(audio.listen(FILM_RATE as usize / 10), vec![0.0; FILM_RATE as usize / 10]);
        let blasts = sound::Blasts { bursts: 1.0, burst: sound::Blast { peak: 100.0, time: 0.01 }, ..Default::default() };
        audio.frame(&sound::Inputs { blasts, ..Default::default() }, None, 1.0, false);
        assert!(audio.listen(FILM_RATE as usize / 10).iter().any(|x| x.abs() > 0.05));
    }

    #[test]
    fn callback_ramps_to_silence_and_resumes_at_device_rate() {
        for rate in [44100, 48000, 96000] {
            let shared = Arc::new(Mutex::new(Target {
                voices: tone(),
                volume: 0.5,
                ..Target::default()
            }));
            let mut renderer = Renderer::new(rate, 2, shared.clone());
            let mut samples = vec![0f32; rate as usize * 2];
            renderer.render(&mut samples);
            assert!(samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
            assert!(samples.iter().any(|s| s.abs() > 0.001));
            assert!(samples.chunks_exact(2).all(|s| s[0] == s[1]));
            shared.lock().unwrap().volume = 0.0;
            renderer.render(&mut samples);
            assert!(samples[samples.len() - 100..].iter().all(|s| s.abs() < 1e-6));
            shared.lock().unwrap().volume = 0.5;
            renderer.render(&mut samples);
            assert!(samples.iter().any(|s| s.abs() > 0.001));
        }
    }

    #[test]
    fn callback_converts_channels_and_never_waits_for_a_writer() {
        for rate in [44100, 48000, 96000] {
            let shared = Arc::new(Mutex::new(Target::default()));
            let mut renderer = Renderer::new(rate, 2, shared.clone());
            let guard = shared.lock().unwrap();
            let mut samples = [123u16; 2050];
            renderer.render(&mut samples);
            assert!(samples.iter().all(|&s| s == 32768));
            drop(guard);
            let mut samples = [f32::NAN; 2050];
            renderer.render(&mut samples);
            assert!(samples.iter().all(|&s| s == 0.0));
        }
    }
}

#[cfg(test)]
mod sink_test {
    use super::*;

    #[test]
    #[ignore = "requires deliberately unavailable audio devices"]
    fn unavailable_device_leaves_flying_available() {
        assert!(std::env::var_os("EZFS_AUDIO_NO_DEVICE").is_some());
        let mut audio = Audio::start(true, 0.5);
        assert!(audio._stream.is_none());
        audio.toggle_mute();
        audio.frame(&sound::Inputs::default(), None, 1.0, false);
    }

    // Run explicitly against an isolated PulseAudio null sink, never a
    // user's speakers: PULSE_SERVER=... audio_test controlled_sink --ignored.
    #[test]
    #[ignore = "requires a controlled audio server"]
    fn controlled_sink() {
        assert!(std::env::var_os("PULSE_SERVER").is_some());
        let target = Arc::new(Mutex::new(Target {
            voices: tone(),
            volume: 0.5,
            ..Target::default()
        }));
        let stream = open(target.clone()).expect("controlled sink opens");
        std::thread::sleep(std::time::Duration::from_millis(3000));
        target.lock().unwrap().volume = 0.0;
        std::thread::sleep(std::time::Duration::from_millis(3000));
        target.lock().unwrap().volume = 0.5;
        std::thread::sleep(std::time::Duration::from_millis(3000));
        drop(stream);
    }
}
