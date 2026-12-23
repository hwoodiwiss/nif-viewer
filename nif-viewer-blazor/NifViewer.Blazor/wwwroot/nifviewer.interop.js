// ES-module interop for NifViewer.Blazor. Wraps the wasm-pack (target=web)
// build of nif-viewer-lib and implements the streaming load-session loop.

import initWasm, * as wasm from "./nif_viewer_lib.js";

const wasmUrl = new URL("./nif_viewer_lib_bg.wasm", import.meta.url);
const REPORT_INTERVAL_MS = 100;

let initializing = null;
// { received, total }; total is null when the server does not tell.
let progress = { received: 0, total: null };
const progressRefs = new Set();

// Downloads and starts the wasm module on first use; later and simultaneous
// calls share that download. progressRef is an optional .NET object to notify.
export async function init(progressRef) {
  if (progressRef) {
    progressRefs.add(progressRef);
    if (initializing) report(progressRef);
  }
  try {
    initializing ??= download().catch((e) => {
      initializing = null; // allow a retry
      throw e;
    });
    await initializing;
  } finally {
    progressRefs.delete(progressRef);
  }
}

async function download() {
  progress = { received: 0, total: null };
  const response = await fetch(wasmUrl);
  if (response.ok && response.body) {
    // Content-Length is the compressed size, but the stream is decompressed.
    const length = Number(response.headers.get("Content-Length"));
    if (length > 0 && !response.headers.get("Content-Encoding")) {
      progress.total = length;
    }
    // Count a copy so the browser can still compile the original as it arrives.
    trackProgress(response.clone()).catch(() => {});
  }
  await initWasm({ module_or_path: response });
}

async function trackProgress(response) {
  const reader = response.body.getReader();
  let reported = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    progress.received += value.length;
    if (performance.now() - reported >= REPORT_INTERVAL_MS) {
      reported = performance.now();
      progressRefs.forEach(report);
    }
  }
  progress.total = progress.received;
  progressRefs.forEach(report);
}

function report(progressRef) {
  progressRef
    .invokeMethodAsync("Report", progress.received, progress.total)
    .catch(() => {}); // the component may be gone
}

// Resolves once the GPU device is ready; rejects
// with the initialisation error otherwise.
export async function attach(canvasId) {
  await init();
  await wasm.attach(canvasId);
}

// { state, error, load: { ticket, name, state, error, diagnostics } }
export async function getStatus() {
  await init();
  return wasm.viewer_status();
}

export async function setCameraSpeed(speed) {
  await init();
  wasm.set_camera_speed(speed);
}

// Control panel drawn on the canvas; hidden unless enabled.
export async function setControlsVisible(visible) {
  await init();
  wasm.set_controls_visible(visible);
}

export async function setLightbox(shown) {
  await init();
  wasm.set_lightbox(shown);
}

export async function setLight(r, g, b, x, y, z, intensity, ambient, autoOrbit) {
  await init();
  wasm.set_light(r, g, b, x, y, z, intensity, ambient, autoOrbit);
}

// Parse the raw NIF block structure (header, blocks, refs) without rendering.
// Returns a plain JS object.
export async function parseNifStructure(bytes) {
  await init();
  return wasm.parse_nif_structure(bytes);
}

const CHUNK_SIZE = 64 * 1024;

// Stream a Uint8Array into the wasm session in 64 KiB chunks.
function streamBytes(path, bytes) {
  wasm.load_session_file_begin(path, bytes.length);
  for (let offset = 0; offset < bytes.length; offset += CHUNK_SIZE) {
    wasm.load_session_file_chunk(path, bytes.subarray(offset, offset + CHUNK_SIZE));
  }
  wasm.load_session_file_end(path);
}

// Ask the .NET resolver for a dependency's bytes; null/undefined = not found.
// .NET byte[] results arrive as base64 strings over the JSON interop channel.
async function resolve(resolverRef, path) {
  if (!resolverRef) return null;
  const result = await resolverRef.invokeMethodAsync("ResolveAsync", path);
  if (result == null) return null;
  if (typeof result === "string") {
    const binary = atob(result);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) {
      bytes[i] = binary.charCodeAt(i);
    }
    return bytes;
  }
  return new Uint8Array(result);
}

// Full session loop, mirroring nif-viewer-webapp/index.js:
// begin -> pending rounds -> texture hints -> finish. Returns { missing }.
export async function loadNif(name, nifBytes, resolverRef) {
  await init();
  wasm.load_session_begin(name, nifBytes);

  const missing = new Set();
  for (let round = 0; round < 4; round++) {
    const pending = wasm.load_session_pending().filter((p) => !missing.has(p));
    if (pending.length === 0) break;

    let progressed = false;
    for (const path of pending) {
      console.debug(`nif-viewer: resolving ${path}`);
      const bytes = await resolve(resolverRef, path);
      if (!bytes) {
        missing.add(path);
        continue;
      }
      streamBytes(path, bytes);
      progressed = true;
    }
    if (!progressed) break;
  }

  // Heuristic texture hints for materials whose .mat never appeared: try to
  // resolve each speculative texture path via the same resolver.
  const hints = wasm.load_session_texture_hints();
  for (const hint of hints) {
    for (const kind of ["color", "normal", "rough", "metal", "ao"]) {
      const path = hint[kind];
      if (!path) continue;
      console.debug(`nif-viewer: resolving texture hint ${path}`);
      const bytes = await resolve(resolverRef, path);
      if (bytes) streamBytes(path, bytes);
    }
  }

  const unresolved = wasm.load_session_finish();
  const status = wasm.viewer_status();
  return { missing: unresolved, ticket: status.load.ticket };
}
