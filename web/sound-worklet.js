// The engine's sound on the audio thread: the synthesiser's wasm
// (sound/src/web.rs), which the page hands over as bytes, run for each
// block of 128 samples from the words the page last sent (web/sound.js).
// It tells the page, a few times a second, what it has heard and made.

class Engine extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const { wasm, aircraft, inputs } = options.processorOptions;
    this.wasm = new WebAssembly.Instance(new WebAssembly.Module(wasm), {}).exports;
    this.wasm.sound_start(sampleRate);
    // Words to start from, for a context rendering offline, which may
    // finish before a message would arrive.
    if (aircraft) this.write(this.wasm.sound_aircraft(), aircraft);
    if (inputs) this.write(this.wasm.sound_inputs(), inputs);
    this.received = 0;
    this.shaftSpeed = 0;
    this.blocks = 0;
    this.squares = 0;
    this.samples = 0;
    this.port.onmessage = (event) => {
      const { aircraft, inputs, other } = event.data;
      if (aircraft) this.write(this.wasm.sound_aircraft(), aircraft);
      if (other) this.write(this.wasm.sound_other(), other);
      if (inputs) {
        this.write(this.wasm.sound_inputs(), inputs);
        this.received += 1;
        this.shaftSpeed = inputs[0];
      }
    };
  }

  write(at, words) {
    new Float64Array(this.wasm.memory.buffer, at, words.length).set(words);
  }

  process(_inputs, outputs) {
    const out = outputs[0];
    const n = out[0].length;
    const samples = new Float32Array(this.wasm.memory.buffer, this.wasm.sound_render(n), n);
    for (const channel of out) channel.set(samples);
    for (let i = 0; i < n; i++) this.squares += samples[i] * samples[i];
    this.samples += n;
    this.blocks += 1;
    if (this.samples >= sampleRate / 4) {
      this.port.postMessage({
        blocks: this.blocks,
        received: this.received,
        shaftSpeed: this.shaftSpeed,
        rms: Math.sqrt(this.squares / this.samples),
      });
      this.squares = 0;
      this.samples = 0;
    }
    return true;
  }
}

registerProcessor("engine", Engine);
