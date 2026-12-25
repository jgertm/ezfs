// The engine's sound in the page: an AudioContext with one AudioWorklet
// node, which runs the synthesiser (web/sound-worklet.js). The app
// (app/src/audio.rs) configures it, hands it the aircraft's words and
// each frame's; this only carries them. Nothing waits on it: where
// audio is unavailable or refused, it stays silent and says why in
// `state()`. README, "Sound".
//
// A browser lets a page make sound only after a user activation: a key,
// a click or a tap. Chrome also counts a pad's button, but only in the
// call of `getGamepads()` that finds it held, and tells the page nothing
// (`NavigatorGamepad::Gamepads`, blink's modules/gamepad/
// navigator_gamepad.cc); `gamepadconnected` comes before it. Firefox
// counts no pad. So while it does not sound, each frame looks for an
// activation or a held button (`look`), and the context is made or
// resumed again until it runs. The Steam Deck's launcher lets the page
// make sound without an activation (deck/src/launcher.rs).
//
// The events are listened to as well: Safari resumes a context only in
// one. The context stops while the page is hidden, which draws no frames
// and so sends no words.

// How often a context that does not run is resumed, ms; and how long it
// may take to run before it counts as refused.
const AGAIN = 250;
const REFUSED = 1000;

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
    this.tried = -Infinity;
    // When a pad's button was first held without sound.
    this.pressed = null;
    const wake = () => this.wake();
    for (const type of ["keydown", "pointerdown", "pointerup", "gamepadconnected"]) addEventListener(type, wake, { capture: true });
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) this.context?.suspend().catch(() => {});
      else this.wake();
    });
  }

  configure(enabled) {
    this.enabled = enabled;
    if (!enabled) this.context?.suspend().catch(() => {});
  }

  // Makes the context, or resumes the one that does not run.
  wake() {
    if (!this.enabled || this.failed || document.hidden) return;
    if (!this.context) this.start();
    else if (this.context.state !== "running") this.context.resume().catch(() => {});
  }

  // Each frame without sound: whether the browser may allow it by now.
  look() {
    const now = performance.now();
    const held = [...(navigator.getGamepads?.() ?? [])].some((pad) => pad?.buttons.some((button) => button.pressed));
    if (held) this.pressed ??= now;
    if ((held || navigator.userActivation?.hasBeenActive) && now - this.tried >= AGAIN) {
      this.tried = now;
      this.wake();
    }
  }

  // Whether the sound waits for a click or a key: a pad flies, and the
  // browser counts none of its buttons.
  refused() {
    return this.enabled && !this.failed && this.context?.state !== "running" && this.last?.[this.last.length - 1] > 0
      && this.pressed !== null && performance.now() - this.pressed > REFUSED && !navigator.userActivation?.hasBeenActive;
  }

  start() {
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
    if (this.enabled && this.context?.state !== "running") this.look();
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
