import workerUrl from "./layout.worker?worker&url";
import { engineProfiler } from "./profiler";
interface Engine {
  layout_catalog(): string;
  layout_request(): string;
  accept_layout(json: string): void;
}
export class LayoutPreparation {
  private worker: Worker;
  private busy = false;
  private disposed = false;
  private capture = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private catalogSent = false;
  private bootstrap?: string;
  constructor(
    private engine: Engine,
    private completed: () => void,
    private failed: (error: Error) => void,
  ) {
    const url = new URL(workerUrl, import.meta.url);
    if (url.origin !== location.origin)
      this.bootstrap = URL.createObjectURL(
        new Blob([`import ${JSON.stringify(url.href)};`], { type: "text/javascript" }),
      );
    this.worker = new Worker(this.bootstrap ?? url, {
      type: "module",
      name: "Open Mars tile layouts",
    });
    this.worker.addEventListener("error", (event) => {
      if (!this.disposed) this.failed(new Error(event.message));
    });
    this.worker.addEventListener("message", ({ data }) => {
      if (this.disposed) return;
      this.busy = false;
      clearTimeout(this.timer);
      if (data.error) {
        this.failed(new Error(data.error));
        return;
      }
      try {
        this.engine.accept_layout(data.json);
        engineProfiler.worker("layout", this.capture, data.started, data.duration, {
          tileLayouts: 1,
        });
        this.completed();
      } catch (error) {
        this.failed(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }
  poll() {
    if (this.busy || this.disposed) return;
    const json = this.engine.layout_request();
    if (json === "{}") return;
    this.busy = true;
    this.capture = engineProfiler.workerCapture();
    this.timer = setTimeout(() => {
      if (!this.disposed) this.failed(new Error("Tile layout preparation timed out"));
    }, 60_000);
    this.worker.postMessage({
      json,
      catalog: this.catalogSent ? undefined : this.engine.layout_catalog(),
    });
    this.catalogSent = true;
  }
  dispose() {
    this.disposed = true;
    clearTimeout(this.timer);
    this.worker.terminate();
    if (this.bootstrap) URL.revokeObjectURL(this.bootstrap);
  }
}
