import init, { LayoutPreparer } from "../../../engine/pkg/preparation/terrain_worker.js";
const ready = init({
  module_or_path: new URL(
    "../../../engine/pkg/preparation/terrain_worker_bg.wasm",
    import.meta.url,
  ),
});
let preparer: LayoutPreparer | undefined;
self.addEventListener("message", async ({ data }) => {
  try {
    await ready;
    preparer ??= new LayoutPreparer(data.catalog);
    const started = performance.timeOrigin + performance.now();
    const json = preparer.prepare(data.json);
    self.postMessage({
      json,
      started,
      duration: performance.timeOrigin + performance.now() - started,
    });
  } catch (error) {
    self.postMessage({ error: String(error) });
  }
});
