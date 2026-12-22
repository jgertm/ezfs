// The changed pixels of a picture, marked on the change in dim grey: the
// hue is the way a pixel went, from DARKER through RECOLOURED, as bright
// as before, to BRIGHTER, and the strength is how far, on a logarithmic
// scale from the least that counts as different to black against white.
// Made here from the two pictures, not stored in the report, whose size
// GitHub limits.
const DARKER = [40, 130, 255];
const RECOLOURED = [255, 40, 220];
const BRIGHTER = [255, 170, 20];
const FAINTEST = 0.35;

const mix = (a, b, t) => a.map((x, i) => x + (b[i] - x) * t);
const luminance = (p, i) => 0.2126 * p[i] + 0.7152 * p[i + 1] + 0.0722 * p[i + 2];
const highlight = (form) => {
  const [before, after] = form.querySelectorAll("img");
  const canvas = form.querySelector("canvas");
  if (canvas.dataset.drawn) return;
  canvas.dataset.drawn = "";
  const [width, height] = [(canvas.width = after.naturalWidth), (canvas.height = after.naturalHeight)];
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const pixels = (image) => {
    context.drawImage(image, 0, 0);
    return context.getImageData(0, 0, width, height);
  };
  const a = pixels(before).data;
  const marked = pixels(after);
  const b = marked.data;
  const tolerance = Number(form.dataset.tolerance);
  for (let i = 0; i < b.length; i += 4) {
    const far = Math.max(Math.abs(a[i] - b[i]), Math.abs(a[i + 1] - b[i + 1]), Math.abs(a[i + 2] - b[i + 2]));
    const way = far && (luminance(b, i) - luminance(a, i)) / far; // -1 to 1
    const grey = 0.4 * luminance(b, i);
    b[i] = b[i + 1] = b[i + 2] = grey;
    if (far > tolerance) {
      const hue = mix(RECOLOURED, way < 0 ? DARKER : BRIGHTER, Math.abs(way));
      const strength = FAINTEST + ((1 - FAINTEST) * Math.log(far / tolerance)) / Math.log(255 / tolerance);
      b.set(mix([grey, grey, grey], hue, strength), i);
    }
  }
  context.putImageData(marked, 0, 0);
};

document.addEventListener("change", async ({ target }) => {
  if (target.name !== "mode" || target.value !== "highlight") return;
  await Promise.all([...target.form.querySelectorAll("img")].map((image) => image.decode()));
  highlight(target.form);
});
