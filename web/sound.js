// The engine's sound in the page: an AudioContext with one AudioWorklet
// node, which runs the synthesiser (web/sound-worklet.js). The app
// (app/src/audio.rs) configures it, hands it the aircraft's words and
// each frame's; this only carries them. Nothing waits on it: where
// audio is unavailable or refused, it stays silent and says why in
// `state()`. README, "Sound".
//
// A browser lets a page make sound only after a user gesture: the
// context is made at the first key or click after the app has
// configured the sound on, and resumed at any later one. A pad's first
// press counts too (`gamepadconnected`, which it fires): Chrome takes
// a press it sees as a user activation, and the Steam Deck's launcher
// lets the page make sound without one (deck/src/launcher.rs).
//
// The context stops while the page is hidden, which draws no frames and
// so sends no words. The gesture resumes any that does not run: Safari
// can leave one "interrupted" after a call.

export class Sound {
  constructor(build) {
    this.build = build;
    this.enabled = false;
    this.context = null;
    this.node = null;
    this.words = null;
    this.last = null;
    this.posted = 0;
    this.passing = 0;
    this.heard = null;
    this.failed = null;
    this.gestured = false;
    const gesture = () => {
      this.gestured = true;
      if (this.context) {
        if (this.enabled && this.context.state !== "running") this.context.resume().catch(() => {});
      } else {
        this.start();
      }
    };
    for (const type of ["keydown", "pointerdown", "gamepadconnected"]) addEventListener(type, gesture, { capture: true });
    document.addEventListener("visibilitychange", () => {
      (document.hidden || !this.enabled ? this.context?.suspend() : this.context?.resume())?.catch(() => {});
    });
  }

  configure(enabled) {
    this.enabled = enabled;
    if (!enabled) this.context?.suspend().catch(() => {});
    else if (this.gestured) this.start();
  }

  start() {
    if (!this.enabled || this.context || this.failed) return;
    try {
      if (typeof AudioWorkletNode === "undefined") throw new Error("no AudioWorklet");
      this.context = new AudioContext({ latencyHint: "interactive" });
      this.context.resume().catch(() => {});
    } catch (error) {
      this.failed = String(error);
      return;
    }
    this.connect().catch((error) => { this.failed = String(error); });
  }

  async connect() {
    const context = this.context;
    const [, wasm] = await Promise.all([
      context.audioWorklet.addModule(`/web/sound-worklet.js?build=${this.build}`),
      fetch(`/sound/sound.wasm?build=${this.build}`).then((response) => {
        if (!response.ok) throw new Error(`sound.wasm: ${response.status}`);
        return response.arrayBuffer();
      }),
    ]);
    const node = new AudioWorkletNode(context, "engine", {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [2],
      processorOptions: { wasm },
    });
    node.port.onmessage = (event) => { this.heard = event.data; };
    node.onprocessorerror = () => { this.failed = "the synthesiser stopped"; };
    node.connect(context.destination);
    this.node = node;
    if (this.words) node.port.postMessage({ aircraft: this.words });
  }

  // The aircraft's words (sound::AIRCRAFT_WORDS), whenever it changes.
  aircraft(words) {
    this.words = words;
    this.node?.port.postMessage({ aircraft: words });
  }

  // An instant's words and the volume (sound::INPUT_WORDS), each frame.
  inputs(words) {
    this.last = words;
    if (!this.node) return;
    this.node.port.postMessage({ inputs: words });
    this.posted += 1;
  }

  // Another aircraft's words: how much of it is heard is the last.
  other(words) {
    this.passing = words[words.length - 1];
    this.node?.port.postMessage({ other: words });
  }

  // What tests and the curious read.
  state() {
    return {
      enabled: this.enabled,
      context: this.context?.state ?? null,
      sampleRate: this.context?.sampleRate ?? null,
      running: this.node !== null,
      posted: this.posted,
      volume: this.last?.[this.last.length - 1] ?? null,
      heard: this.heard,
      passing: this.passing,
      failed: this.failed,
    };
  }
}
