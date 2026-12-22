// The models of a report, in 3D: main and the change, both seen by one
// camera, so that the view is the same in each mode and after each blink.
// Zebra stripes on the skin show creases and waves.
// Bundled with three.js into one script (//comparisons:models).
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

const BLINK = 600; // ms that each model shows

// Stripes that a smooth skin mirrors, from the direction in which it
// reflects the view. A step in a stripe is a crease, and a bend or a
// ripple in it is a wave in the skin. The normals are those of the model.
const ZEBRA = {
  side: THREE.DoubleSide,
  vertexShader: `
    varying vec3 at, normalAt;
    void main() {
      vec4 seen = modelViewMatrix * vec4(position, 1.0);
      at = seen.xyz;
      normalAt = normalMatrix * normal;
      gl_Position = projectionMatrix * seen;
    }`,
  fragmentShader: `
    varying vec3 at, normalAt;
    void main() {
      vec3 n = normalize(normalAt) * (gl_FrontFacing ? 1.0 : -1.0);
      vec3 mirrored = (vec4(reflect(normalize(at), n), 0.0) * viewMatrix).xyz;
      float across = asin(clamp(dot(mirrored, normalize(vec3(0.35, 1.0, 0.2))), -1.0, 1.0)) * 4.0;
      float wide = max(fwidth(across), 1e-4);
      float stripe = smoothstep(-wide, wide, abs(fract(across) - 0.5) - 0.25);
      gl_FragColor = vec4(vec3(mix(0.02, 0.95, stripe)), 1.0);
    }`,
};

const parse = async (element) => {
  const bytes = Uint8Array.from(atob(element.value), (c) => c.charCodeAt(0));
  return (await new GLTFLoader().parseAsync(bytes.buffer, "")).scene;
};

const view = async (form) => {
  const pair = form.querySelector(".pair");
  const names = [...pair.querySelectorAll("figcaption")];
  const models = await Promise.all([...form.querySelectorAll("data")].map(parse));

  const renderer = new THREE.WebGLRenderer({ antialias: true, canvas: pair.querySelector("canvas") });
  renderer.setPixelRatio(devicePixelRatio);
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.setScissorTest(true);
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x8a939c);
  scene.environment = new THREE.PMREMGenerator(renderer).fromScene(new RoomEnvironment()).texture;
  scene.add(...models);

  // From ahead of the left wing, all of both models in sight. The nose
  // is at -z, the left wing at -x, and up is y.
  const sphere = models.reduce((box, model) => box.expandByObject(model), new THREE.Box3()).getBoundingSphere(new THREE.Sphere());
  const camera = new THREE.PerspectiveCamera(30, 1, sphere.radius / 100, sphere.radius * 100);
  const controls = new OrbitControls(camera, renderer.domElement);
  controls.target.copy(sphere.center);
  camera.position.copy(sphere.center).addScaledVector(new THREE.Vector3(-1, 0.45, -1.2).normalize(), sphere.radius * 3.4);

  const mode = () => form.elements.mode?.value;
  const zebra = new THREE.ShaderMaterial(ZEBRA);
  let shown = 0; // while it blinks
  const draw = () => {
    const [width, height] = [pair.clientWidth, renderer.domElement.clientHeight];
    renderer.setSize(width, height, false);
    const views = mode() === "side" ? [0, 1] : [mode() === "blink" ? shown : 0];
    const across = width / views.length;
    scene.overrideMaterial = form.elements.zebra.checked ? zebra : null;
    camera.aspect = across / height;
    camera.updateProjectionMatrix();
    views.forEach((n, column) => {
      models.forEach((model, m) => (model.visible = m === n));
      renderer.setViewport(column * across, 0, across, height);
      renderer.setScissor(column * across, 0, across, height);
      renderer.render(scene, camera);
    });
    names.forEach((name, n) => (name.hidden = !views.includes(n)));
    // What is shown, for the test.
    form.dataset.shown = views.join();
    form.dataset.camera = camera.position.toArray().concat(controls.target.toArray()).map((x) => x.toFixed(3)).join();
  };
  controls.addEventListener("change", draw);
  form.addEventListener("change", draw);
  new ResizeObserver(draw).observe(pair);
  setInterval(() => {
    if (mode() !== "blink") return;
    shown = 1 - shown;
    draw();
  }, BLINK);
  controls.update();
  draw();
};

for (const form of document.querySelectorAll(".models")) {
  view(form).catch((error) => (form.querySelector(".pair").textContent = `The model cannot be shown: ${error.message}`));
}
