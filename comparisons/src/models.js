// The models of a report, in 3D: main and the change, both seen by one
// camera, so that the view is the same in each mode and after each blink.
// Bundled with three.js into one script (//comparisons:models).
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

const BLINK = 600; // ms that each model shows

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
  let shown = 0; // while it blinks
  const draw = () => {
    const [width, height] = [pair.clientWidth, renderer.domElement.clientHeight];
    renderer.setSize(width, height, false);
    const views = mode() === "side" ? [0, 1] : [mode() === "blink" ? shown : 0];
    const across = width / views.length;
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
