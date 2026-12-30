import { LayoutPreparation } from "./layoutPreparation";
import { downloadBoard, previousBoardCache } from "./boardDownloads";
import { kitFiles, loadKitAssets } from "./kitAssets";
import { TerrainPreparation } from "./terrainPreparation";
import { backendPreference, type BackendPreference, type EngineBackend } from "./backend";
import { readHudInsets, subscribeHudInsets } from "../hooks/useHudInsets";
import { getLayoutMode, subscribeLayoutMode } from "../hooks/useLayoutMode";
import type { SceneDiagnostics } from "./diagnostics";
import type { EngineStatus } from "./status";
import type {
  AssetDemand,
  FocusTarget,
  OverlayFrame,
  MenuPlacement,
  WorldEntry,
  SceneSound,
  SceneEvent,
  SceneSnapshot,
} from "./scene.generated";
import { invalidateWorldAssets, loadWorldAssets, worldFiles } from "./worldAssets";
import { EngineMeter, type EnginePerformance } from "./performance";
import { CameraMotion, wheelZoom } from "./cameraMotion";
import { useCameraSettingsStore } from "../stores/cameraSettingsStore";
import { engineProfiler } from "./profiler";
import { FrameLimiter, renderDimensions, residentGraphicsKey } from "./graphics";
import { useGraphicsSettingsStore } from "../stores/graphicsSettingsStore";
import type { GraphicsSettings } from "./scene.generated";

interface Renderer {
  submitted_frames(): number;
  performance_stats(): string;
  browser_device(): unknown;
  linear_memory(): WebAssembly.Memory;
  set_profiling(active: boolean, hostTimeMs: number): void;
  set_profile_context(context: number): void;
  drain_profile(maxEvents: number): string;
  frame(width: number, height: number, deltaSeconds: number): boolean;
  prepare_cpu(): boolean;
  layout_catalog(): string;
  layout_request(): string;
  accept_layout(json: string): void;
  terrain_request(): Uint8Array;
  accept_terrain(bytes: Uint8Array): boolean;
  preparation(): string;
  supports_compute(): boolean;
  supports_storage_buffers(): boolean;
  max_texture_dimension_2d(): number;
  take_sounds(): string;
  set_scene(json: string, settled: boolean): string;
  set_menu(json: string): string;
  set_world_entry(json: string): void;
  set_graphics(json: string): void;
  set_focus(json: string): string;
  menu_pointer(x: number, y: number): void;
  asset_demand(): string;
  detail_demand(): string;
  set_reduced_motion(reduced: boolean): void;
  finish_kit_assets(): void;
  install_kit_asset(id: string, filename: string, bytes: Uint8Array): void;
  install_asset(request: number, id: string, filename: string, bytes: Uint8Array): void;
  asset_stats(): string;
  pointer(x: number, y: number, clientX: number, clientY: number, inspect: boolean): string;
  hover(x: number, y: number, clientX: number, clientY: number): string;
  camera_input(yaw: number, pitch: number, zoom: number, reset: boolean): void;
  viewport(
    metrics: Float32Array,
    physicalWidth: number,
    physicalHeight: number,
    compact: boolean,
  ): void;
  scene_stats(): string;
  overlay_frame(): string;
  free(): void;
}

interface WasmModule {
  default(input: { module_or_path: Uint8Array }): Promise<unknown>;
  Engine: { create(canvas: HTMLCanvasElement): Promise<Renderer> };
}
const modules = new Map<EngineBackend, Promise<WasmModule>>();
const initialized = new Set<EngineBackend>();
const loaders = {
  webgpu: () => import("../../../engine/pkg/webgpu/openmars_engine.js"),
  webgl2: () => import("../../../engine/pkg/webgl2/openmars_engine.js"),
};
const urls = {
  webgpu: new URL("../../../engine/pkg/webgpu/openmars_engine_bg.wasm", import.meta.url),
  webgl2: new URL("../../../engine/pkg/webgl2/openmars_engine_bg.wasm", import.meta.url),
};

async function loadModule(backend: EngineBackend) {
  let promise = modules.get(backend);
  if (!promise) {
    promise = loaders[backend]();
    modules.set(backend, promise);
  }
  try {
    return await promise;
  } catch (error) {
    modules.delete(backend);
    throw error;
  }
}

interface RendererFailure {
  backend: EngineBackend;
  message: string;
  at: number;
  stage: string;
  graphics: string;
  wasmBytes: number;
  nativePreparation: string;
  nativeAssets: string;
  nativePerformance: string;
}

function saveFailure(failure: RendererFailure, recoveryFailures?: string[]) {
  try {
    sessionStorage.setItem(
      "openmars.renderer.failure",
      JSON.stringify({ ...failure, recoveryFailures }),
    );
  } catch {
    /* Storage may be unavailable. */
  }
}

export function startEngine(
  host: HTMLElement,
  report: (status: EngineStatus) => void,
  preference: BackendPreference = backendPreference(),
  onEvent: (event: SceneEvent) => void = () => {},
  onSound: (event: SceneSound) => void = () => {},
  onOverlay: (frame: OverlayFrame | null) => void = () => {},
  onBoardProgress: (progress: number | null) => void = () => {},
) {
  let disposed = false;
  let graphics = useGraphicsSettingsStore.getState().settings;
  let applyGraphics: ((settings: GraphicsSettings) => void) | undefined;
  let paused = false;
  let cleanupAttempt = () => {};
  let sceneJSON = "null";
  let sceneSnapshot: SceneSnapshot | null = null;
  let menuJSON = "null";
  let entryJSON = JSON.stringify({
    tiles: "settled",
    lighting: "steady",
  } satisfies WorldEntry);
  let focusJSON = JSON.stringify({
    type: "body",
    body: "mars",
  } satisfies FocusTarget);
  let sceneMapId: string | null = null;
  let applyFocus: ((json: string) => void) | undefined;
  let applyMenu: ((json: string) => void) | undefined;
  let applyEntry: ((json: string) => void) | undefined;
  let sceneGameId: string | null = null;
  const backends: EngineBackend[] = preference === "auto" ? ["webgpu", "webgl2"] : [preference];
  let triedDeviceRecovery = false;
  let recoveryTimer: number | undefined;
  let recoveryView: {
    gameId: string | null;
    focus: string;
    camera: SceneDiagnostics["camera"];
  } | null = null;
  let sceneDelivery: "snapshot" | "live" = "snapshot";
  let applyScene: ((json: string, delivery: "snapshot" | "live") => void) | undefined;
  let readSceneStats: (() => SceneDiagnostics | null) | undefined;
  let performanceActive = false;
  let readPerformance: (() => EnginePerformance | null) | undefined;
  let activatePerformance: ((active: boolean) => void) | undefined;
  let resetFrameClock: (() => void) | undefined;
  let cameraCommand: ((zoom: number, reset: boolean) => void) | undefined;
  let readAssetStats: (() => Record<string, number>) | undefined;
  let clearCameraMotion: (() => void) | undefined;
  const emit = (status: EngineStatus) => {
    if (!disposed) report(status);
  };

  const startBackend = async (backend: EngineBackend) => {
    const abort = new AbortController();
    const { signal } = abort;
    const canvas = document.createElement("canvas");
    canvas.setAttribute("aria-label", "Open Mars game world");
    canvas.tabIndex = 0;
    canvas.dataset.engineBackend = backend;
    canvas.style.cssText = "display:block;width:100%;height:100%;touch-action:none";
    host.replaceChildren(canvas);
    // Resize notifications avoid forcing DOM layout on every submitted frame.
    // Pointer events still measure the live rectangle for accurate coordinates.
    let canvasSize: Pick<DOMRectReadOnly, "width" | "height"> = canvas.getBoundingClientRect();
    const resizeObserver = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry) {
        canvasSize = entry.contentRect;
        viewportDirty = true;
      }
    });
    resizeObserver.observe(canvas);
    let viewportDirty = true;
    const unsubscribeLayout = subscribeLayoutMode(() => {
      viewportDirty = true;
    });
    let hudInsets = readHudInsets();
    const unsubscribeInsets = subscribeHudInsets(() => {
      hudInsets = readHudInsets();
      viewportDirty = true;
    });
    signal.addEventListener(
      "abort",
      () => {
        resizeObserver.disconnect();
        unsubscribeInsets();
        unsubscribeLayout();
      },
      { once: true },
    );
    let engine: Renderer | undefined;
    let meter: EngineMeter | undefined;
    let unregisterNative: (() => void) | undefined;
    let unregisterDevice: (() => void) | undefined;
    let appliedScene: SceneSnapshot | null = null;
    let frame = 0;
    let ready = false;
    let started = false;
    let failed = false;
    let preparation = "";
    let overlayJSON = "";
    let assetDownload: AbortController | undefined;
    let detailDownload: AbortController | undefined;
    let detailKey = "";
    let assetRequest: number | null = null;
    let requiresAssets = false;
    let downloadingAssets = false;
    let sceneTimer: number | undefined;
    const cpuChannel = new MessageChannel();
    let cpuScheduled = false;
    let cpuToken = 0;
    let terrainPreparation: TerrainPreparation | undefined;
    let layoutPreparation: LayoutPreparation | undefined;
    const cancelCpu = () => {
      cpuScheduled = false;
      cpuToken++;
    };
    let resolveReady: () => void;
    let rejectReady: (reason: unknown) => void;
    const cameraMotion = new CameraMotion();
    clearCameraMotion = () => cameraMotion.clear();
    const firstFrame = new Promise<void>((resolve, reject) => {
      resolveReady = resolve;
      rejectReady = reject;
    });
    // Download/creation may fail before the first-frame promise is awaited.
    void firstFrame.catch(() => {});
    const aborted = new Promise<never>((_, reject) => {
      signal.addEventListener(
        "abort",
        () => {
          reject(signal.reason);
          rejectReady(signal.reason);
        },
        { once: true },
      );
    });
    void aborted.catch(() => {});
    let timer: number | undefined;
    const startupProgress = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(
        () => abort.abort(new Error("The renderer did not finish starting.")),
        60_000,
      );
    };
    startupProgress();
    cleanupAttempt = () => {
      engineProfiler.resetFrameGap();
      engineProfiler.flush();
      unregisterNative?.();
      unregisterNative = undefined;
      unregisterDevice?.();
      unregisterDevice = undefined;
      meter?.setActive(false);
      meter = undefined;
      readPerformance = undefined;
      activatePerformance = undefined;
      onOverlay(null);
      onBoardProgress(null);
      applyScene = undefined;
      applyMenu = undefined;
      applyEntry = undefined;
      applyFocus = undefined;
      cameraCommand = undefined;
      readAssetStats = undefined;
      readSceneStats = undefined;
      resetFrameClock = undefined;
      cameraMotion.clear();
      clearCameraMotion = undefined;
      detailDownload?.abort();
      detailKey = "";
      assetDownload?.abort();
      window.clearTimeout(sceneTimer);
      cancelCpu();
      cpuChannel.port1.close();
      cpuChannel.port2.close();
      layoutPreparation?.dispose();
      layoutPreparation = undefined;
      terrainPreparation?.dispose();
      terrainPreparation = undefined;
      window.clearTimeout(timer);
      abort.abort();
      cancelAnimationFrame(frame);
      const previous = engine;
      engine = undefined;
      try {
        previous?.free();
      } catch (error) {
        console.error("Renderer cleanup failed", error);
      }
    };

    if (
      backend === "webgpu" &&
      (!window.isSecureContext || !(navigator as Navigator & { gpu?: unknown }).gpu)
    ) {
      throw new Error("WebGPU is unavailable in this browser or connection.");
    }
    emit({
      phase: "loading",
      backend,
      message: "Loading renderer",
      loaded: 0,
      total: null,
    });
    const endModule = engineProfiler.span("wasm.module", { backend }, "loading.wait");
    let module: WasmModule;
    try {
      module = await Promise.race([loadModule(backend), aborted]);
    } finally {
      endModule();
    }
    if (disposed) throw new Error("Renderer disposed");
    if (!initialized.has(backend)) {
      const endDownload = engineProfiler.span("wasm.download", { backend }, "loading.wait");
      let bytes: Uint8Array;
      try {
        const response = await fetch(urls[backend], { signal });
        if (!response.ok) throw new Error(`Renderer download failed (${response.status})`);
        const rawTotal = Number(response.headers.get("content-length"));
        const total = !response.headers.get("content-encoding") && rawTotal > 0 ? rawTotal : null;
        const chunks: Uint8Array[] = [];
        let loaded = 0;
        if (response.body) {
          const reader = response.body.getReader();
          while (true) {
            const { value, done } = await reader.read();
            if (done) break;
            chunks.push(value);
            loaded += value.byteLength;
            startupProgress();
            emit({
              phase: "loading",
              backend,
              message: "Loading renderer",
              loaded,
              total,
            });
          }
        } else {
          const chunk = new Uint8Array(await response.arrayBuffer());
          chunks.push(chunk);
          loaded = chunk.length;
        }
        bytes = new Uint8Array(loaded);
        let offset = 0;
        for (const chunk of chunks) {
          bytes.set(chunk, offset);
          offset += chunk.length;
        }
        if (signal.aborted) throw signal.reason;
      } finally {
        endDownload();
      }
      const endCompile = engineProfiler.span("wasm.compile", { backend }, "loading.wait");
      try {
        await module.default({ module_or_path: bytes });
      } finally {
        endCompile();
      }
      initialized.add(backend);
    }
    startupProgress();
    emit({ phase: "preparing", backend, message: "Preparing renderer" });
    const endCreation = engineProfiler.span("engine.create", { backend }, "loading.wait");
    const creation = module.Engine.create(canvas).then((created) => {
      if (signal.aborted) {
        created.free();
        throw signal.reason;
      }
      return created;
    });
    try {
      engine = await Promise.race([creation, aborted]);
    } finally {
      endCreation();
    }
    const menuAssets = new Set<string>();
    let background: Promise<Cache | undefined> | undefined;
    let staged: Cache | undefined;
    let installingKit = false;
    let kitReady = false;
    const preloadBoard = () => {
      if (!engine || background || kitReady || sceneSnapshot || menuJSON === "null") return;
      const world = worldFiles(engine.max_texture_dimension_2d());
      const files = [...kitFiles(), ...world.filter(({ id }) => !menuAssets.has(id))];
      background = downloadBoard(files, signal, onBoardProgress).finally(() => {
        if (!signal.aborted) onBoardProgress(null);
      });
    };
    const profilingEngine = engine;
    engine.set_graphics(JSON.stringify(graphics));
    applyGraphics = (settings) => engine?.set_graphics(JSON.stringify(settings));
    unregisterNative = engineProfiler.native({
      setEnabled: (active, hostNowMs) => profilingEngine.set_profiling(active, hostNowMs),
      setContext: (context) => profilingEngine.set_profile_context(context),
      drain: (maxEvents) => JSON.parse(profilingEngine.drain_profile(maxEvents)),
    });
    unregisterDevice = engineProfiler.device(profilingEngine.browser_device());
    engineProfiler.metadata({
      backend,
      devicePixelRatio: window.devicePixelRatio,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
    });
    meter = new EngineMeter(engine, backend, canvas);
    meter.setActive(performanceActive);
    activatePerformance = (active) => meter?.setActive(active);
    readPerformance = () =>
      meter?.sample(paused || document.hidden ? "paused" : ready ? "rendering" : "preparing") ??
      null;
    const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
    const updateMotion = () => {
      cameraMotion.clear();
      engine?.set_reduced_motion(motion.matches);
    };
    updateMotion();
    motion.addEventListener("change", updateMotion, { signal });
    const moveCamera = (yaw: number, pitch: number, zoom: number) => {
      if (!engine || (yaw === 0 && pitch === 0 && zoom === 0)) {
        return;
      }
      if (motion.matches || useCameraSettingsStore.getState().smoothing === 0) {
        cameraMotion.clear();
        engine.camera_input(yaw, pitch, zoom, false);
      } else {
        cameraMotion.add(yaw, pitch, zoom);
      }
    };
    const resetMenuPointer = () => engine?.menu_pointer(0, 0);
    window.addEventListener(
      "pointermove",
      (event) => {
        if (menuJSON === "null" || sceneGameId !== null) return;
        const typing = document.activeElement?.matches(
          "input,textarea,select,[contenteditable='true']",
        );
        if (
          motion.matches ||
          event.pointerType !== "mouse" ||
          typing ||
          document.querySelector("[role='dialog'][aria-modal='true']")
        ) {
          resetMenuPointer();
          return;
        }
        engine?.menu_pointer(
          (event.clientX / window.innerWidth - 0.5) * 0.12,
          (event.clientY / window.innerHeight - 0.5) * 0.08,
        );
      },
      { signal },
    );
    window.addEventListener("blur", resetMenuPointer, { signal });
    window.addEventListener("focusin", resetMenuPointer, { signal });
    window.addEventListener("pointercancel", resetMenuPointer, { signal });

    readSceneStats = () => (engine ? JSON.parse(engine.scene_stats()) : null);
    readAssetStats = () => (engine ? JSON.parse(engine.asset_stats()) : {});
    const fail = (error: unknown) => {
      if (failed || signal.aborted || disposed) return;
      failed = true;
      const message = error instanceof Error ? error.message : String(error);
      const recoverDevice =
        started &&
        backend === "webgpu" &&
        /^DeviceLost\b/i.test(message) &&
        (!triedDeviceRecovery || preference === "auto");
      let nativePreparation = "unavailable";
      let nativeAssets = "unavailable";
      let nativePerformance = "unavailable";
      let wasmBytes = 0;
      try {
        // Record capacity before diagnostic serialization, which can itself
        // fail when allocation is the reason the renderer stopped.
        if (recoverDevice) {
          const camera = readSceneStats?.()?.camera;
          if (camera) recoveryView = { gameId: sceneGameId, focus: focusJSON, camera };
        }
        wasmBytes = engine?.linear_memory().buffer.byteLength ?? 0;
        nativePreparation = engine?.preparation() ?? "unavailable";
        nativePerformance = engine?.performance_stats() ?? "unavailable";
        const assets = readAssetStats?.() ?? {};
        const kit = readSceneStats?.()?.kit;
        // Keep this below the recorder's per-string limit, as valid JSON.
        nativeAssets = JSON.stringify({
          activeCameras: assets.activeCameras,
          encodedKitBytes: assets.encodedKitBytes,
          releasedKitBytes: assets.releasedKitBytes,
          kitBufferPool: assets.kitBufferPool,
          terrainRevision: assets.terrainRevision,
          terrainRequestedRevision: assets.terrainRequestedRevision,
          terrainTransitioning: assets.terrainTransitioning,
          kitTiles: kit?.tiles,
          kitInstances: kit?.instances,
          kitPending: kit?.pending,
          kitReady: kit?.ready,
        });
      } catch {
        // A lost device may also make inspection fail. Preserve the original cause.
      }
      const details = {
        backend,
        nativePreparation,
        nativeAssets,
        nativePerformance,
        wasmBytes,
        stage: started ? "running" : "startup",
        graphics: JSON.stringify(graphics),
      };
      const failure = { ...details, message, at: Date.now() };
      saveFailure(failure);
      console.error("Open Mars renderer failed", error, details);
      engineProfiler.failure(error, details);
      if (requiresAssets) {
        invalidateWorldAssets();
      }
      if (!started) {
        rejectReady(error);
      } else {
        cleanupAttempt();
        if (recoverDevice) {
          // A restarted browser GPU process can temporarily refuse new adapters.
          // After a second loss on WebGPU, proceed directly to the fallback.
          const candidates: EngineBackend[] = triedDeviceRecovery ? ["webgl2"] : backends;
          triedDeviceRecovery = true;
          emit({ phase: "preparing", backend, message: "Restoring the renderer" });
          recoveryTimer = window.setTimeout(() => void startBackends(candidates, failure), 750);
        } else {
          emit({ phase: "error", stage: "running", backend, message });
        }
      }
    };
    // Device loss can arrive while rendering is paused or the queue is stalled.
    const device = profilingEngine.browser_device() as {
      lost?: Promise<{ message: string }>;
    } | null;
    void device?.lost?.then((info) => fail(new Error(`DeviceLost: ${info.message}`)));
    // Generation lives in a dedicated worker. Bounded packing tasks can also
    // run between animation frames; GPU publication stays in frame().
    const prepareCpu = () => {
      cpuScheduled = false;
      if (!engine || disposed || signal.aborted || document.hidden || (paused && ready)) {
        return;
      }
      try {
        terrainPreparation?.poll();
        layoutPreparation?.poll();
        if (engine.prepare_cpu()) {
          // MessageChannel yields without nested setTimeout's timer clamping.
          // Native packing still bounds the amount of work in each task.
          cpuScheduled = true;
          cpuChannel.port2.postMessage(++cpuToken);
        }
      } catch (error) {
        fail(error);
      }
    };
    cpuChannel.port1.addEventListener("message", ({ data }) => {
      if (cpuScheduled && data === cpuToken) prepareCpu();
    });
    cpuChannel.port1.start();
    const sceneProgress = () => {
      window.clearTimeout(sceneTimer);
      sceneTimer = window.setTimeout(
        () => fail(new Error("The world did not finish loading.")),
        60_000,
      );
    };
    const applyDelivery = (outcome: string) => {
      if (!engine) return;
      if (!["replace", "resync", "live"].includes(outcome)) {
        throw new Error("Unknown scene delivery outcome");
      }
      const demand: AssetDemand = JSON.parse(engine.asset_demand());
      if (!appliedScene) {
        for (const asset of demand.assets) menuAssets.add(asset.id);
      }
      const changed = demand.request !== assetRequest;
      if (outcome === "live" && !changed) return;
      const wasReady = ready;
      ready = false;
      preparation = "";
      emit({ phase: "preparing", backend, message: "Preparing scene" });
      if (!changed) {
        // Quiet snapshots keep the current stream and cannot extend its deadline.
        if (wasReady) {
          sceneProgress();
        }
        return;
      }
      detailDownload?.abort();
      detailKey = "";
      assetDownload?.abort();
      window.clearTimeout(sceneTimer);
      assetRequest = demand.request;
      requiresAssets = demand.assets.length > 0;
      downloadingAssets = false;
      // Scene preparation now owns the timeout. A slow cold load can span many
      // minutes while installs and GPU warming continue to make progress.
      window.clearTimeout(timer);
      sceneProgress();
      if (demand.assets.length === 0) return;
      const download = new AbortController();
      assetDownload = download;
      downloadingAssets = true;
      const endAssets = engineProfiler.span(
        "assets.download",
        { backend, assets: demand.assets.length },
        "loading.wait",
      );
      void loadWorldAssets(
        demand,
        download.signal,
        engine.max_texture_dimension_2d(),
        (message, loaded, total) => {
          if (!staged && !download.signal.aborted && assetRequest === demand.request) {
            emit({ phase: "loading", backend, message, loaded, total });
          }
        },
        (id, filename, bytes) => {
          download.signal.throwIfAborted();
          if (engine && !signal.aborted && assetRequest === demand.request) {
            const endInstall = engineProfiler.span(
              "asset.install",
              { asset: id, bytes: bytes.byteLength },
              "loading.cpu",
            );
            try {
              engine.install_asset(demand.request, id, filename, bytes);
              sceneProgress();
            } finally {
              endInstall();
            }
          }
        },
        staged,
      )
        .then(() => {
          endAssets();
          if (!download.signal.aborted && assetRequest === demand.request) {
            downloadingAssets = false;
            emit({
              phase: "preparing",
              backend,
              message: "Preparing world assets",
            });
          }
        })
        .catch((error) => {
          endAssets();
          if (!download.signal.aborted && assetRequest === demand.request) fail(error);
        });
    };
    const refreshDetail = () => {
      if (!engine) return;
      const demand: AssetDemand = JSON.parse(engine.detail_demand());
      const key = demand.request + "/" + (demand.assets[0]?.id ?? "");
      if (key === detailKey) return;
      detailDownload?.abort();
      detailKey = key;
      if (!demand.assets.length) return;
      const controller = new AbortController();
      detailDownload = controller;
      void loadWorldAssets(
        demand,
        controller.signal,
        engine.max_texture_dimension_2d(),
        () => {},
        (id, filename, bytes) => {
          if (!controller.signal.aborted)
            engine?.install_asset(demand.request, id, filename, bytes);
        },
        staged,
      ).catch((error: unknown) => {
        if (!controller.signal.aborted) {
          console.warn("Colony surface detail unavailable", error);
          detailKey = "";
        }
      });
    };
    // Keep the menu interactive until a game actually needs the kit. Scene
    // updates during this wait are coalesced into the latest full snapshot.
    const prepareKit = async () => {
      installingKit = true;
      window.clearTimeout(timer);
      window.clearTimeout(sceneTimer);
      try {
        staged = await (background ?? previousBoardCache());
        if (signal.aborted || !engine || !sceneSnapshot) return;
        sceneProgress();
        await loadKitAssets(
          signal,
          (id, filename, bytes) => {
            engine!.install_kit_asset(id, filename, bytes);
            if (sceneSnapshot) sceneProgress();
          },
          staged,
        );
        signal.throwIfAborted();
        engine.finish_kit_assets();
        terrainPreparation = new TerrainPreparation(engine, prepareCpu, fail);
        layoutPreparation = new LayoutPreparation(engine, prepareCpu, fail);
        kitReady = true;
        if (sceneSnapshot) applyScene?.(sceneJSON, "snapshot");
      } finally {
        installingKit = false;
      }
    };
    applyScene = (json, delivery) => {
      if (sceneSnapshot && !kitReady) {
        ready = false;
        emit({ phase: "preparing", backend, message: "Preparing game assets" });
        if (!installingKit) {
          void prepareKit().catch((error) => {
            if (!signal.aborted) fail(error);
          });
        }
        return;
      }
      try {
        const endScene = engineProfiler.span("scene.apply", { delivery }, "scene.cpu");
        try {
          if (engine) {
            engine.set_profile_context(engineProfiler.scene(sceneSnapshot, appliedScene));
            const outcome = engine.set_scene(json, delivery === "snapshot" || !ready);
            appliedScene = sceneSnapshot;
            if (outcome !== "live") {
              cameraMotion.clear();
            }
            if (json !== "null") engine.set_focus(focusJSON);
            applyDelivery(outcome);
            refreshDetail();
          }
        } finally {
          endScene();
        }
      } catch (error) {
        fail(error);
      }
    };
    applyMenu = (json) => {
      try {
        if (engine) applyDelivery(engine.set_menu(json));
      } catch (error) {
        fail(error);
      }
    };
    applyFocus = (json) => {
      try {
        cameraMotion.clear();
        if (engine && kitReady && sceneGameId !== null) {
          applyDelivery(engine.set_focus(json));
          refreshDetail();
        }
      } catch (error) {
        fail(error);
      }
    };
    applyEntry = (json) => {
      try {
        engine?.set_world_entry(json);
      } catch (error) {
        fail(error);
      }
    };
    // Establish the local backdrop before asking for the authoritative scene.
    // Only the final audience is downloaded, including on a backend retry.
    engine.set_menu(menuJSON);
    applyScene(sceneJSON, sceneDelivery);
    applyEntry(entryJSON);
    cameraCommand = (zoom, reset) => {
      if (engine && ready && !paused) {
        if (reset) {
          cameraMotion.clear();
          engine.camera_input(0, 0, 0, true);
        } else {
          moveCamera(0, 0, zoom * useCameraSettingsStore.getState().zoomSensitivity);
        }
      }
    };
    const pointers = new Map<
      number,
      {
        x: number;
        y: number;
        startX: number;
        startY: number;
        button: number;
        dragged: boolean;
      }
    >();
    const dispatchPointer = (event: PointerEvent, hover: boolean, inspect = false) => {
      if (!engine || paused || !ready || document.hidden) {
        return;
      }
      const bounds = canvas.getBoundingClientRect();
      if (!bounds.width || !bounds.height) {
        return;
      }
      const x = (event.clientX - bounds.left) / bounds.width;
      const y = (event.clientY - bounds.top) / bounds.height;
      try {
        const result: SceneEvent | null = JSON.parse(
          hover
            ? engine.hover(x, y, event.clientX, event.clientY)
            : engine.pointer(x, y, event.clientX, event.clientY, inspect),
        );
        if (result) {
          if (hover) {
            canvas.style.cursor = result.type === "body-hovered" ? "pointer" : "default";
          }
          onEvent(result);
        }
      } catch (error) {
        fail(error);
      }
    };
    const clearHover = () => {
      canvas.style.cursor = "default";
      if (engine && ready) {
        const result: SceneEvent | null = JSON.parse(engine.hover(-1, -1, 0, 0));
        if (result) {
          onEvent(result);
        }
      }
    };
    canvas.addEventListener(
      "pointerdown",
      (event) => {
        if (paused || !ready || (event.button !== 0 && event.button !== 2)) {
          return;
        }
        canvas.setPointerCapture(event.pointerId);
        pointers.set(event.pointerId, {
          x: event.clientX,
          y: event.clientY,
          startX: event.clientX,
          startY: event.clientY,
          button: event.button,
          dragged: false,
        });
        if (pointers.size > 1) {
          for (const pointer of pointers.values()) {
            pointer.dragged = true;
          }
          clearHover();
        }
      },
      { signal },
    );
    canvas.addEventListener(
      "pointermove",
      (event) => {
        const previous = pointers.get(event.pointerId);
        if (!previous) {
          if (pointers.size === 0 && event.pointerType === "mouse") {
            dispatchPointer(event, true);
          }
          return;
        }
        if (!engine || !ready || paused || document.hidden) {
          pointers.clear();
          return;
        }
        const other = [...pointers.entries()].find(([id]) => id !== event.pointerId)?.[1];
        if (other) {
          const before = Math.hypot(previous.x - other.x, previous.y - other.y);
          const after = Math.hypot(event.clientX - other.x, event.clientY - other.y);
          if (before > 1 && after > 1) {
            moveCamera(
              0,
              0,
              Math.log(before / after) * useCameraSettingsStore.getState().zoomSensitivity,
            );
          }
        } else {
          if (
            !previous.dragged &&
            Math.hypot(event.clientX - previous.startX, event.clientY - previous.startY) > 8
          ) {
            previous.dragged = true;
            clearHover();
          }
          if (previous.dragged) {
            const sensitivity = 0.006 * useCameraSettingsStore.getState().orbitSensitivity;
            moveCamera(
              -(event.clientX - previous.x) * sensitivity,
              (event.clientY - previous.y) * sensitivity,
              0,
            );
          }
        }
        previous.x = event.clientX;
        previous.y = event.clientY;
      },
      { signal },
    );
    canvas.addEventListener(
      "pointerup",
      (event) => {
        const previous = pointers.get(event.pointerId);
        pointers.delete(event.pointerId);
        if (canvas.hasPointerCapture(event.pointerId)) {
          canvas.releasePointerCapture(event.pointerId);
        }
        if (
          previous &&
          !previous.dragged &&
          Math.hypot(event.clientX - previous.startX, event.clientY - previous.startY) <= 8
        ) {
          dispatchPointer(event, false, previous.button === 2);
        }
      },
      { signal },
    );
    const cancelPointer = (event: PointerEvent) => {
      if (pointers.delete(event.pointerId)) {
        cameraMotion.clear();
      }
    };
    canvas.addEventListener("pointercancel", cancelPointer, { signal });
    canvas.addEventListener("lostpointercapture", cancelPointer, { signal });
    canvas.addEventListener("pointerleave", clearHover, { signal });
    canvas.addEventListener(
      "wheel",
      (event) => {
        if (!engine || paused || !ready || sceneJSON === "null") {
          return;
        }
        event.preventDefault();
        moveCamera(
          0,
          0,
          wheelZoom(
            event.deltaY,
            event.deltaMode,
            canvas.clientHeight,
            useCameraSettingsStore.getState(),
          ),
        );
        clearHover();
      },
      { signal, passive: false },
    );
    window.addEventListener(
      "keydown",
      (event) => {
        if (
          !engine ||
          paused ||
          !ready ||
          sceneJSON === "null" ||
          event.ctrlKey ||
          event.metaKey ||
          event.altKey
        ) {
          return;
        }
        const target = event.target;
        if (
          target instanceof Element &&
          target.closest("input, textarea, select, button, [contenteditable='true']")
        ) {
          return;
        }
        if (event.key === "Home") {
          event.preventDefault();
          cameraCommand?.(0, true);
        } else if (["+", "=", "-", "_"].includes(event.key)) {
          event.preventDefault();
          cameraCommand?.(event.key === "+" || event.key === "=" ? -0.2 : 0.2, false);
        }
      },
      { signal },
    );
    canvas.addEventListener("contextmenu", (event) => event.preventDefault(), {
      signal,
    });
    let lastFrameTime: number | undefined;
    const limiter = new FrameLimiter();
    resetFrameClock = () => {
      lastFrameTime = undefined;
      limiter.reset();
      engineProfiler.resetFrameGap();
      cameraMotion.clear();
    };
    document.addEventListener(
      "visibilitychange",
      () => {
        resetFrameClock?.();
        if (document.hidden) {
          cancelCpu();
        }
      },
      { signal },
    );
    const draw = (timestamp: number) => {
      if (disposed || signal.aborted) return;
      if ((sceneSnapshot && !kitReady) || (ready && !limiter.due(timestamp, graphics.frameLimit))) {
        frame = requestAnimationFrame(draw);
        return;
      }
      layoutPreparation?.poll();
      const profiling = engineProfiler.active;
      const profileStart = profiling ? performance.now() : 0;
      const endDraw = engineProfiler.span("browser.frame", undefined, "browser.cpu");
      let activeFrame = false;
      try {
        if (engine && !document.hidden && (!paused || !ready)) {
          const bounds = canvasSize;
          if (bounds.width > 0 && bounds.height > 0) {
            activeFrame = true;
            if (profiling) engineProfiler.animationFrame(timestamp, true);
            const limit = engine.max_texture_dimension_2d();
            const {
              width,
              height,
              ratio: dpr,
            } = renderDimensions(
              bounds.width,
              bounds.height,
              window.devicePixelRatio,
              limit,
              graphics.renderScale,
            );
            if (canvas.width !== width || canvas.height !== height) {
              engineProfiler.mark("canvas.resize", { width, height, dpr });
              engineProfiler.metadata({
                renderWidth: width,
                renderHeight: height,
                renderScale: dpr,
              });
              viewportDirty = true;
              if (canvas.width !== width) canvas.width = width;
              if (canvas.height !== height) canvas.height = height;
            }
            if (viewportDirty) {
              const insets = hudInsets;
              engine.viewport(
                new Float32Array([
                  bounds.width,
                  bounds.height,
                  insets.top,
                  insets.bottom,
                  insets.left,
                  insets.right,
                ]),
                width,
                height,
                getLayoutMode().isCompact,
              );
              viewportDirty = false;
            }
            const delta =
              paused || lastFrameTime === undefined
                ? 0
                : Math.min((timestamp - lastFrameTime) / 1000, 0.1);
            lastFrameTime = timestamp;
            const cameraStep = cameraMotion.step(
              delta,
              useCameraSettingsStore.getState().smoothing,
            );
            if (cameraStep.some((value) => value !== 0)) {
              engine.camera_input(...cameraStep, false);
            }
            const beforeFrames = meter?.active ? meter.beforeFrame() : 0;
            const beforeFrameTime = meter?.active ? performance.now() : 0;
            const rendered = engine.frame(width, height, delta);
            if (meter?.active) meter.afterFrame(beforeFrames, performance.now() - beforeFrameTime);
            if (!cpuScheduled) {
              prepareCpu();
            }
            if (!engine) {
              endDraw();
              if (profiling && activeFrame) {
                engineProfiler.cpuFrame(performance.now() - profileStart);
                engineProfiler.afterFrame();
              }
              return;
            }
            const nextOverlay = engine.overlay_frame();
            if (nextOverlay !== overlayJSON) {
              overlayJSON = nextOverlay;
              const endOverlay = engineProfiler.span("overlay.deliver", undefined, "bridge.cpu");
              try {
                onOverlay(JSON.parse(nextOverlay) as OverlayFrame);
              } finally {
                endOverlay();
              }
            }
            for (const event of JSON.parse(engine.take_sounds()) as SceneSound[]) {
              onSound(event);
            }
            if (!ready && !downloadingAssets) {
              const stage = engine.preparation();
              if (stage !== preparation) {
                preparation = stage;
                sceneProgress();
                emit({ phase: "preparing", backend, message: stage });
              }
            }
            if (rendered && !ready && !downloadingAssets) {
              ready = true;
              started = true;
              if (recoveryView) {
                if (recoveryView.gameId === sceneGameId && recoveryView.focus === focusJSON) {
                  const current = readSceneStats?.()?.camera;
                  const saved = recoveryView.camera;
                  if (current && !saved.framing && current.distance > 0 && saved.distance > 0) {
                    const zoom = Math.log(saved.distance / current.distance);
                    const steps = Math.max(1, Math.ceil(Math.abs(zoom)));
                    for (let step = 0; step < steps; step++) {
                      engine.camera_input(
                        (saved.yaw - current.yaw) / steps,
                        (saved.pitch - current.pitch) / steps,
                        zoom / steps,
                        false,
                      );
                    }
                  }
                }
                recoveryView = null;
              }
              window.clearTimeout(timer);
              window.clearTimeout(sceneTimer);
              emit({
                phase: "ready",
                backend,
                message: "Ready",
                scene: appliedScene
                  ? { gameId: appliedScene.gameId, mapId: appliedScene.mapId }
                  : null,
                capabilities: {
                  computeShaders: engine.supports_compute(),
                  storageBuffers: engine.supports_storage_buffers(),
                  maxTextureDimension2D: engine.max_texture_dimension_2d(),
                },
              });
              resolveReady();
              preloadBoard();
            }
          } else {
            lastFrameTime = undefined;
            engineProfiler.resetFrameGap();
          }
        } else {
          lastFrameTime = undefined;
          engineProfiler.resetFrameGap();
        }
        frame = requestAnimationFrame(draw);
      } catch (error) {
        endDraw();
        if (profiling && activeFrame) {
          engineProfiler.cpuFrame(performance.now() - profileStart);
          engineProfiler.afterFrame();
        }
        fail(error);
        return;
      }
      endDraw();
      if (profiling && activeFrame) {
        engineProfiler.cpuFrame(performance.now() - profileStart);
        engineProfiler.afterFrame();
      }
    };
    frame = requestAnimationFrame(draw);
    await firstFrame;
  };

  async function startBackends(candidates: EngineBackend[], loss?: RendererFailure) {
    const failures: string[] = [];
    for (const backend of candidates) {
      if (disposed) return;
      try {
        await startBackend(backend);
        return;
      } catch (error) {
        if (!disposed) {
          engineProfiler.failure(error, { backend });
        }
        cleanupAttempt();
        if (disposed) return;
        failures.push(`${backend}: ${error instanceof Error ? error.message : String(error)}`);
        if (loss) saveFailure(loss, failures);
      }
    }
    emit({
      phase: "error",
      stage: loss ? "running" : "startup",
      backend: loss?.backend,
      message: failures.join(" "),
    });
  }
  void startBackends(backends);

  return {
    setPerformanceActive(active: boolean) {
      performanceActive = active;
      activatePerformance?.(active);
    },
    performance() {
      return readPerformance?.() ?? null;
    },
    camera(zoom: number, reset = false) {
      cameraCommand?.(zoom, reset);
    },
    sceneStats() {
      return readSceneStats?.() ?? null;
    },
    assetStats() {
      return readAssetStats?.() ?? null;
    },
    setWorldEntry(entry: WorldEntry) {
      if (disposed) {
        return;
      }
      const json = JSON.stringify(entry);
      if (json === entryJSON) {
        return;
      }
      entryJSON = json;
      applyEntry?.(json);
    },
    setMenu(placement: MenuPlacement | null) {
      if (disposed) return;
      const json = JSON.stringify(placement);
      if (json === menuJSON) return;
      menuJSON = json;
      applyMenu?.(json);
    },
    setFocus(focus: FocusTarget) {
      if (disposed) return;
      const json = JSON.stringify(focus);
      if (json === focusJSON) return;
      focusJSON = json;
      applyFocus?.(json);
    },
    setScene(scene: SceneSnapshot | null, delivery: "snapshot" | "live" = "live") {
      if (disposed) {
        return;
      }
      if (scene?.gameId !== sceneGameId || scene?.mapId !== sceneMapId)
        focusJSON = JSON.stringify({
          type: "body",
          body: "mars",
        } satisfies FocusTarget);
      sceneGameId = scene?.gameId ?? null;
      sceneMapId = scene?.mapId ?? null;
      const endSnapshot = engineProfiler.span("scene.serialize", undefined, "bridge.cpu");
      let json: string;
      try {
        json = JSON.stringify(scene);
      } finally {
        endSnapshot();
      }
      if (json === sceneJSON && delivery === "live") {
        return;
      }
      sceneJSON = json;
      sceneSnapshot = scene;
      sceneDelivery = delivery;
      applyScene?.(json, delivery);
    },
    setGraphics(settings: GraphicsSettings) {
      if (residentGraphicsKey(graphics) !== residentGraphicsKey(settings)) {
        throw new Error("Resident quality changes require a fresh renderer");
      }
      graphics = settings;
      applyGraphics?.(settings);
    },
    setPaused(value: boolean) {
      if (paused !== value) {
        clearCameraMotion?.();
        paused = value;
        resetFrameClock?.();
      }
    },
    dispose() {
      disposed = true;
      window.clearTimeout(recoveryTimer);
      cleanupAttempt();
      host.replaceChildren();
    },
  };
}
