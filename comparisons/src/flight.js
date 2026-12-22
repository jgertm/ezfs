// Plays the videos of a flight together (flight.rs), frame by frame: a
// <video> does not say when it shows which frame, and two of them drift.
//
// The videos have 60 frames for each second of the flight. "At the frame
// rate of the Deck", a frame stays until the Deck had the next one ready,
// so that the picture is as smooth or as rough as it was there.
(() => {
  const AHEAD = 12; // frames decoded before they are due

  /** A video, decoded a little before what is asked of it. */
  class Reel {
    constructor(file, about) {
      this.file = file;
      this.about = about;
      this.starts = about.sizes.reduce((all, size) => [...all, all.at(-1) + size], [about.start]);
      this.ready = new Map();
      // The frames before `first` are over, those from `fed` on not yet
      // given to the decoder. At the start there are none.
      this.first = Infinity;
      this.fed = 0;
      this.failed = null;
      this.decoder = new VideoDecoder({
        output: (frame) => {
          const n = Math.round((frame.timestamp * about.rate) / 1e6);
          if (n < this.first) return frame.close();
          this.ready.set(n, frame);
        },
        error: (error) => (this.failed = error),
      });
    }

    clear(until) {
      for (const [n, frame] of this.ready) {
        if (n >= until) continue;
        frame.close();
        this.ready.delete(n);
      }
      this.first = until;
    }

    restart(n) {
      const { codec, settings, size, group } = this.about;
      this.clear(Infinity);
      this.decoder.reset();
      this.decoder.configure({
        codec,
        description: this.file.subarray(settings[0], settings[0] + settings[1]),
        codedWidth: size[0],
        codedHeight: size[1],
        optimizeForLatency: true,
      });
      this.fed = n - (n % group);
    }

    /** Frame n, or nothing if it is not decoded yet. */
    frame(n) {
      const { rate, sizes, group } = this.about;
      if (this.failed) throw this.failed;
      if (n < this.first || n >= this.fed + group) this.restart(n);
      this.clear(n);
      const until = Math.min(n + AHEAD, sizes.length);
      for (; this.fed < until; this.fed++) {
        const data = this.file.subarray(this.starts[this.fed], this.starts[this.fed + 1]);
        this.decoder.decode(new EncodedVideoChunk({ type: this.fed % group ? "delta" : "key", timestamp: (this.fed * 1e6) / rate, data }));
        // The last frames come out only if the decoder knows them as such.
        if (this.fed + 1 === sizes.length) this.decoder.flush().catch((e) => { if (e.name !== "AbortError") this.failed = e; });
      }
      return this.ready.get(n);
    }
  }

  /** When the Deck had which frame ready: [seconds, frame], in order. */
  const shown = ({ intervals, rate }) => {
    const all = [[0, 0]];
    for (let s = 0; ; ) {
      const n = Math.floor(s * rate + 1e-6);
      if (n >= intervals.length) return all;
      s += intervals[n] / 1000;
      all.push([s, n]);
    }
  };

  const start = (form) => {
    const sides = [...form.querySelectorAll("data")].map((data, side) => {
      const about = JSON.parse(data.dataset.about);
      const file = Uint8Array.from(atob(data.value), (c) => c.charCodeAt(0));
      const canvas = form.querySelectorAll("canvas")[side];
      return { about, reel: new Reel(file, about), shown: shown(about), drawn: -1, count: 0, canvas, context: canvas.getContext("2d"), says: form.querySelectorAll("output")[side] };
    });
    const { rate } = sides[0].about;
    const frames = Math.max(...sides.map((s) => s.about.sizes.length));
    const { play, back, on, speed, timed } = form.elements;
    const seek = form.querySelector(".seek");
    let [at, playing, last] = [0, false, 0];

    /** The frame that a side shows at a time of the flight. */
    const due = (side, t) => {
      const n = playing && timed.checked ? side.shown.findLast(([s]) => s <= t)[1] : Math.floor(t * rate + 1e-6);
      return Math.min(n, side.about.sizes.length - 1);
    };
    const set = (value) => {
      playing = value;
      play.textContent = playing ? "Pause" : "Play";
    };
    const go = (n) => (at = Math.min(Math.max(n, 0), frames - 1) / rate);
    const tick = (now) => {
      requestAnimationFrame(tick);
      const step = playing ? (Math.min(now - last, 100) / 1000) * speed.value : 0;
      last = now;
      const next = at + step < frames / rate ? at + step : 0;
      const want = sides.map((side) => due(side, next));
      try {
        // Both or neither: a side that is late holds the other.
        const pictures = sides.map((side, i) => side.drawn === want[i] || side.reel.frame(want[i]));
        if (!pictures.every(Boolean)) return;
        sides.forEach((side, i) => {
          if (side.drawn === want[i]) return;
          side.context.drawImage(pictures[i], 0, 0);
          side.drawn = want[i];
          side.count++;
        });
      } catch (error) {
        form.querySelector(".at").textContent = `This browser cannot play the video: ${error.message}`;
        return;
      }
      at = next;
      const n = Math.floor(at * rate + 1e-6);
      seek.value = n;
      for (const side of sides) side.says.textContent = `${(side.about.intervals[n] ?? NaN).toFixed(1)} ms`;
      form.querySelector(".at").textContent = `${at.toFixed(2)} s, frame ${n}`;
      form.dataset.drawn = sides.map((side) => side.drawn).join();
      form.dataset.count = sides.map((side) => side.count).join();
    };

    play.addEventListener("click", () => set(!playing));
    for (const [button, by] of [[back, -1], [on, 1]])
      button.addEventListener("click", () => {
        set(false);
        go(Math.floor(at * rate + 1e-6) + by);
      });
    seek.addEventListener("input", () => go(+seek.value));
    requestAnimationFrame(tick);
  };

  document.querySelectorAll(".flight").forEach(start);
})();
