// Portable WebGPU smoke test using a generated NIF (no game assets).
// Serves dist/ under a nested URL, waits for viewer readiness, loads a
// red-textured quad through load_nif, waits for the "rendered" milestone and
// samples the presented canvas, then checks mouse, keyboard and controller
// (simulated) input and the control panel.
// Usage: node scripts/webgpu-smoke.mjs <browser.exe> [light box screenshot.png] [blended screenshot.png]
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import puppeteer from "puppeteer-core";

const [browserExe] = process.argv.slice(2);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const dist = path.join(root, "nif-viewer-webapp", "dist");

// dist/ bundles nif-viewer-lib/pkg, which is easy to forget to rebuild.
const newest = (dir, pattern) =>
  Math.max(0, ...fs.readdirSync(dir, { recursive: true })
    .filter((file) => pattern.test(file))
    .map((file) => fs.statSync(path.join(dir, file)).mtimeMs));
const built = newest(path.join(root, "nif-viewer-lib", "pkg"), /\.wasm$/);
const sources = ["nif-scene", "nif-viewer-bevy", "nif-viewer-lib"]
  .map((crate) => newest(path.join(root, crate, "src"), /\.(rs|wesl)$/));
if (built < Math.max(...sources) || newest(dist, /\.wasm$/) < built) {
  console.error("FAIL: dist/ is older than the Rust sources. Run `wasm-pack build --release` in nif-viewer-lib, then `npm run build`.");
  process.exit(1);
}
const prefix = "/nested/app/";

const mime = (p) =>
  p.endsWith(".html") ? "text/html"
  : p.endsWith(".js") ? "text/javascript"
  : p.endsWith(".wasm") ? "application/wasm"
  : p.endsWith(".json") ? "application/json"
  : "text/plain";

const server = http.createServer((req, res) => {
  const url = decodeURIComponent(req.url.split("?")[0]);
  if (!url.startsWith(prefix)) return res.writeHead(404).end();
  const file = path.join(dist, url.slice(prefix.length) || "index.html");
  fs.readFile(file, (err, data) =>
    err ? res.writeHead(404).end() : res.writeHead(200, { "content-type": mime(file) }).end(data));
});
await new Promise((r) => server.listen(0, r));
const base = `http://127.0.0.1:${server.address().port}${prefix}`;

const browser = await puppeteer.launch({
  executablePath: browserExe,
  headless: "new",
  args: ["--enable-unsafe-webgpu", "--enable-features=Vulkan", "--use-angle=d3d11"],
});
let failed = false;
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 800, height: 600 });
  const consoleLines = [];
  page.on("console", (m) => {
    consoleLines.push(m.text());
    console.log(`[page] ${m.text()}`);
  });
  await page.goto(base, { waitUntil: "load" });

  const status = await page.evaluate(async () => {
    const wait = async (pred, ms) => {
      const end = performance.now() + ms;
      while (performance.now() < end) {
        const s = window.nifViewer?.viewer_status();
        if (s && pred(s)) return s;
        await new Promise((r) => setTimeout(r, 50));
      }
      return window.nifViewer?.viewer_status();
    };
    const ready = await wait((s) => s.state !== "initializing", 20000);
    if (ready?.state !== "ready") return ready;

    // Generated FO3/NV NiTriStrips quad (mirrors nif-viewer-lib/tests/regression.rs),
    // optionally with a NiAlphaProperty that blends by source alpha.
    const makeNif = (blended) => {
    const out = [];
    const u8 = (v) => out.push(v & 255);
    const u16 = (v) => { u8(v); u8(v >> 8); };
    const u32 = (v) => { u16(v & 0xffff); u16(v >>> 16); };
    const f32 = (v) => { const b = new Uint8Array(new Float32Array([v]).buffer); out.push(...b); };
    const str = (s) => { u32(s.length); for (const c of s) u8(c.charCodeAt(0)); };
    const block = (fn) => { const start = out.length; fn(); return out.splice(start); };
    const shape = block(() => {
      u32(0); u32(0); u32(0xffffffff); u32(14);
      [10, 20, 30].forEach(f32); [1, 0, 0, 0, 1, 0, 0, 0, 1].forEach(f32); f32(2);
      if (blended) { u32(2); u32(2); u32(4); } else { u32(1); u32(2); }
      u32(0xffffffff); u32(1); u32(0xffffffff); u32(0); u32(0xffffffff); u8(0);
    });
    const data = block(() => {
      u32(0); u16(4); u8(0); u8(0); u8(1);
      [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]].flat().forEach(f32);
      u16(1); u8(1); for (let i = 0; i < 4; i++) [0, 0, 1].forEach(f32);
      for (let i = 0; i < 16; i++) u8(0); u8(1); for (let i = 0; i < 16; i++) f32(1);
      [[0, 0], [1, 0], [0, 1], [1, 1]].flat().forEach(f32);
      u16(0); u32(0xffffffff); u16(2); u16(1); u16(4); u8(1); [0, 1, 2, 3].forEach(u16);
    });
    const shader = block(() => { u32(0xffffffff); u32(0); u32(0xffffffff); for (let i = 0; i < 22; i++) u8(0); u32(3); });
    const textures = block(() => { u32(2); str("textures\\test.dds"); str("textures\\test_n.dds"); });
    const alpha = block(() => { u32(0xffffffff); u32(0); u32(0xffffffff); u16(0x10ed); u8(0); });
    const blocks = [shape, data, shader, textures, ...(blended ? [alpha] : [])];
    const names = ["NiTriStrips", "NiTriStripsData", "BSShaderPPLightingProperty", "BSShaderTextureSet", "NiAlphaProperty"].slice(0, blocks.length);
    for (const c of "Gamebryo File Format, Version 20.2.0.7\n") u8(c.charCodeAt(0));
    u32(0x14020007); u8(1); u32(11); u32(blocks.length); u32(34); [1, 0, 1, 0, 1, 0].forEach(u8);
    u16(names.length); names.forEach(str);
    names.forEach((_, i) => u16(i)); blocks.forEach((b) => u32(b.length));
    u32(1); u32(4); str("quad"); u32(0); blocks.forEach((b) => out.push(...b)); u32(1); u32(0);
    return new Uint8Array(out);
    };

    const dds = [];
    {
      const u8 = (v) => dds.push(v & 255);
      const u32 = (v) => { for (let i = 0; i < 4; i++) u8(v >>> (i * 8)); };
      "DDS ".split("").forEach((c) => u8(c.charCodeAt(0)));
      u32(124); u32(0x100f); u32(4); u32(4); u32(16); u32(0); u32(1);
      for (let i = 0; i < 11; i++) u32(0);
      u32(32); u32(0x41); u32(0); u32(32); [0xff, 0xff00, 0xff0000, 0xff000000].forEach(u32);
      u32(0x1000); for (let i = 0; i < 4; i++) u32(0);
      for (let i = 0; i < 16; i++) [200, 40, 40, 255].forEach(u8);
    }
    window.nifViewer.set_controls_visible(false);
    window.nifViewer.set_light(1, 1, 1, -0.4, -0.8, -0.45, 8, 0.25, false);
    window.loadQuad = (name, blended) => {
      window.nifViewer.load_nif(name, makeNif(blended), { "textures/test.dds": new Uint8Array(dds) });
      return wait((s) => s.load.name === name && ["rendered", "failed"].includes(s.load.state), 10000);
    };
    return window.loadQuad("quad.nif", false);
  });
  console.log("status:", JSON.stringify(status));
  if (status?.load?.state !== "rendered") throw new Error("model did not reach the rendered milestone");
  // Hosts such as EsmParser's browser smoke test wait for this console message.
  if (!consoleLines.some((l) => l.includes("loaded NIF model: quad.nif"))) {
    throw new Error("missing 'loaded NIF model: quad.nif' console message");
  }

  await new Promise((r) => setTimeout(r, 500));
  const canvas = await page.$("#nif-canvas");
  const capture = async () => page.evaluate(async (png) => {
    const img = new Image();
    img.src = `data:image/png;base64,${png}`;
    await img.decode();
    const c = new OffscreenCanvas(img.width, img.height);
    const ctx = c.getContext("2d");
    ctx.drawImage(img, 0, 0);
    const px = (x, y) => Array.from(ctx.getImageData(x, y, 1, 1).data);
    const all = ctx.getImageData(0, 0, img.width, img.height).data;
    let covered = 0;
    let sumX = 0;
    for (let i = 0; i < all.length; i += 4) {
      if (all[i] > 20) {
        covered++;
        sumX += (i / 4) % img.width;
      }
    }
    return {
      size: [img.width, img.height],
      centre: px(img.width >> 1, img.height >> 1),
      corner: px(2, 2),
      covered,
      meanX: sumX / covered,
    };
  }, await canvas.screenshot({ encoding: "base64" }));
  const sample = await capture();
  console.log("canvas:", JSON.stringify(sample));
  const [r, g, b] = sample.centre;
  if (!(r > g + 40 && r > b + 40)) throw new Error("textured quad not visible at canvas centre");
  if (sample.corner.slice(0, 3).some((v) => v > 10)) throw new Error("background is not clear");

  const box = await canvas.boundingBox();
  const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
  const settle = () => new Promise((r) => setTimeout(r, 300));
  const drag = async (button, dx, dy) => {
    await page.mouse.move(cx, cy);
    await settle();
    await page.mouse.down({ button });
    await settle();
    await page.mouse.move(cx + dx, cy + dy, { steps: 10 });
    await settle();
    await page.mouse.up({ button });
    await settle();
    return capture();
  };
  const press = async (key, delay = 100) => {
    await page.keyboard.press(key, { delay });
    await settle();
    return capture();
  };
  const check = (name, ok, shot) => {
    console.log(`${name}:`, JSON.stringify(shot));
    if (!ok) throw new Error(`${name} did not work`);
  };
  const near = (a, b, tolerance) => Math.abs(a - b) <= tolerance;
  const reset = async (after) => {
    const shot = await press("Home");
    check(`reset after ${after}`, shot.covered === sample.covered, shot);
  };

  // The quad is tilted, so its nearer half shifts a little more than the cursor.
  let shot = await drag("left", 100, 0);
  check("left drag rotates the model", !near(shot.covered, sample.covered, 200), shot);
  await reset("rotating");
  await page.keyboard.down("Shift");
  shot = await drag("left", 150, 0);
  await page.keyboard.up("Shift");
  check("shift+drag moves the model with the cursor", near(shot.meanX, sample.meanX + 150, 20), shot);
  await reset("moving");
  shot = await drag("middle", -150, 0);
  check("middle drag moves the model with the cursor", near(shot.meanX, sample.meanX - 150, 20), shot);
  await reset("middle drag");
  shot = await drag("right", 80, 0);
  check("right drag looks around", shot.meanX < sample.meanX - 50, shot);
  await reset("looking");
  await page.mouse.move(cx, cy);
  await page.mouse.wheel({ deltaY: -200 });
  await settle();
  shot = await capture();
  check("wheel moves closer", shot.covered > sample.covered * 1.05, shot);
  await reset("wheel");
  shot = await press("w", 400);
  check("W moves closer", shot.covered > sample.covered * 1.05, shot);
  await reset("W");
  shot = await press("l", 400);
  check("L rotates the model", !near(shot.covered, sample.covered, 200), shot);
  await reset("L");
  await press("o");
  shot = await drag("right", 150, 0);
  check("orbit keeps the model centred", near(shot.meanX, sample.meanX, 60) && shot.covered !== sample.covered, shot);
  await press("o");
  await reset("orbiting");

  // The viewer polls navigator.getGamepads() every frame.
  await page.evaluate(() => {
    const pad = {
      id: "Simulated", index: 0, connected: true, mapping: "standard", timestamp: 0,
      axes: [0, 0, 0, 0],
      buttons: Array.from({ length: 17 }, () => ({ pressed: false, touched: false, value: 0 })),
    };
    navigator.getGamepads = () => [pad];
    window.pad = (axes, buttons = []) => {
      pad.axes = axes;
      pad.buttons.forEach((b, i) => { b.pressed = buttons.includes(i); b.value = +b.pressed; });
    };
  });
  await settle();
  const pad = async (axes, buttons) => {
    await page.evaluate((a, b) => window.pad(a, b), axes, buttons);
    await new Promise((r) => setTimeout(r, 400));
    await page.evaluate(() => window.pad([0, 0, 0, 0]));
    await settle();
    return capture();
  };
  const padReset = async (what) => {
    shot = await pad([0, 0, 0, 0], [1]);
    check(`controller reset after ${what}`, shot.covered === sample.covered, shot);
  };
  shot = await pad([0, -1, 0, 0]);
  check("left stick up moves closer", shot.covered > sample.covered * 1.05, shot);
  await padReset("moving");
  shot = await pad([0, 0, 0.6, 0]);
  check("right stick looks right", shot.meanX < sample.meanX - 20 || shot.covered === 0, shot);
  await padReset("looking");
  shot = await pad([0, 0, 1, 0], [4]);
  check("shoulder and right stick turn the model", shot.covered < sample.covered * 0.97 && Math.abs(shot.meanX - sample.meanX) < 40, shot);
  await padReset("turning");

  // Panel positions are measured from the top right corner of the canvas.
  const onPanel = (right, top) => [box.x + box.width - right, box.y + top];
  await page.evaluate(() => window.nifViewer.set_controls_visible(true));
  await settle();
  await page.mouse.move(...onPanel(22, 108));
  await settle();
  await page.mouse.down();
  await page.mouse.move(...onPanel(300, 108), { steps: 10 });
  await settle();
  await page.mouse.up();
  await page.mouse.wheel({ deltaY: 0 });
  await settle();
  shot = await capture();
  check("the red slider removes red light", shot.centre[0] < 60, shot);
  await page.evaluate(() => {
    window.nifViewer.set_light(1, 1, 1, -0.4, -0.8, -0.45, 8, 0.25, false);
    window.nifViewer.set_controls_visible(false);
  });
  await settle();
  shot = await capture();
  check("using the panel leaves the view alone", shot.covered === sample.covered, shot);
  await page.evaluate(() => window.nifViewer.set_controls_visible(true));
  await settle();
  await page.mouse.click(...onPanel(243, 299), { delay: 100 });
  await new Promise((r) => setTimeout(r, 1000));
  shot = await capture();
  check("the checkbox shows the light box", shot.corner[0] > 100, shot);
  if (process.argv[3]) await canvas.screenshot({ path: process.argv[3] });
  shot = await press("b");
  check("B hides the light box", shot.corner[0] < 10, shot);
  // Blended meshes must draw on a large canvas. This quad is too simple to
  // trigger the repeated blocks described in nif-viewer-bevy/src/main_pass.rs;
  // check that with a complex model and the "Single render pass" checkbox.
  await page.evaluate(() => {
    window.nifViewer.set_controls_visible(false);
    const canvas = document.getElementById("nif-canvas");
    canvas.style.cssText = "position:fixed;inset:0;width:100vw;height:100vh;z-index:1";
  });
  await page.setViewport({ width: 1976, height: 1112 });
  await settle();
  const large = [];
  for (const blended of [false, true]) {
    const name = `large-${blended}.nif`;
    const loaded = await page.evaluate((...args) => window.loadQuad(...args), name, blended);
    if (loaded?.load?.state !== "rendered") throw new Error(`${name} did not render`);
    await new Promise((r) => setTimeout(r, 1000));
    large.push(await capture());
    if (process.argv[4]) await canvas.screenshot({ path: process.argv[4] });
  }
  const [solid, blended] = large;
  check("a blended quad covers the same area as a solid one", solid.size[0] > 1900 && solid.covered > 0 && near(blended.covered, solid.covered, solid.covered / 100) && near(blended.meanX, solid.meanX, 5), { solid, blended });
  console.log("PASS: WebGPU canvas shows generated quads and responds to mouse, keyboard, controller and panel");
} catch (e) {
  failed = true;
  console.error(`FAIL: ${e.message}`);
} finally {
  await browser.close();
  server.close();
}
process.exit(failed ? 1 : 0);
