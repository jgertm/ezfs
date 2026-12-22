// Plays two sounds in turn, two seconds each, and says which is heard. Each
// turn goes on where that sound's last one ended.
const TURN = 2; // s
const FADE = 0.004; // s, at the ends of a turn, against clicks

const samples = (data) => {
  const bytes = Uint8Array.from(atob(data.value), (c) => c.charCodeAt(0));
  return Float32Array.from(new Int16Array(bytes.buffer), (v) => (v / 32768) * data.dataset.gain);
};

// Both in one, and the length of a turn, in samples.
const switched = (a, b, rate) => {
  const shortest = Math.min(a.length, b.length);
  const turn = Math.min(TURN * rate, shortest);
  const turns = Math.floor(shortest / turn);
  const out = new Float32Array(2 * turns * turn);
  for (let i = 0; i < out.length; i++) {
    const n = Math.floor(i / turn);
    const at = i % turn;
    const near = Math.min(at, turn - 1 - at) / (FADE * rate);
    out[i] = [a, b][n % 2][Math.floor(n / 2) * turn + at] * Math.min(1, near);
  }
  return [out, turn];
};

let audio;
let stop = () => {};
document.addEventListener("click", ({ target }) => {
  const button = target.closest?.(".sound button");
  if (!button) return;
  const again = button.getAttribute("aria-pressed") === "true";
  stop();
  if (again) return;
  audio ??= new AudioContext();
  audio.resume();
  const pair = [...button.querySelectorAll("data")];
  if (pair.length === 1) pair.push(pair[0]);
  const rate = Number(pair[0].dataset.rate);
  const [sound, turn] = switched(...pair.map(samples), rate);
  const buffer = audio.createBuffer(1, sound.length, rate);
  buffer.copyToChannel(sound, 0);
  const source = new AudioBufferSourceNode(audio, { buffer, loop: true });
  source.connect(audio.destination);
  const start = audio.currentTime;
  source.start(start);
  const output = button.closest("article").querySelector("output");
  let frame;
  const tell = () => {
    const heard = pair[Math.floor(((audio.currentTime - start) * rate) / turn) % 2];
    output.className = heard.className;
    output.textContent = heard.dataset.name;
    frame = requestAnimationFrame(tell);
  };
  button.setAttribute("aria-pressed", "true");
  tell();
  stop = () => {
    source.stop();
    cancelAnimationFrame(frame);
    button.removeAttribute("aria-pressed");
    output.className = output.textContent = "";
    stop = () => {};
  };
});
