import { test, expect } from "@playwright/test";
import sharp from "sharp";
import type { startEngine } from "../src/engine/runtime";
import { sceneGame, setTileAppearance } from "./fixtures/scene";

type Runtime = ReturnType<typeof startEngine>;
type Probe = { runtime: Runtime; failure: string; ready: boolean };
type Stepper = { pause(): void; step(): Promise<void>; resume(): void };

test("finishes populated-board LOD batches while replacements wait for publication", async ({
  browser,
  baseURL,
}) => {
  test.skip(!test.info().project.name.startsWith("engine"));
  test.setTimeout(300_000);
  const backend = test.info().project.name === "engine-webgl2" ? "webgl2" : "webgpu";
  const game = sceneGame("populated-lod-publication");
  game.currentPlayer.pendingTileSelection = undefined;
  const tiles = [...game.board.tiles].sort(
    (a, b) =>
      Math.hypot(a.coordinates.q, a.coordinates.r) - Math.hypot(b.coordinates.q, b.coordinates.r),
  );
  for (const [index, tile] of tiles.slice(0, 28).entries()) {
    tile.occupiedBy = {
      type: index % 3 === 0 ? "greenery-tile" : "city-tile",
      tags: [],
    };
    setTileAppearance(tile, 38 + index);
  }
  const mine = game.board.tiles.find((t) => t.coordinates.q === 0 && t.coordinates.r === 3)!;
  mine.occupiedBy = { type: "mining-tile", tags: [] };
  setTileAppearance(mine, 38);
  const count = game.board.tiles.filter((tile) => tile.occupiedBy).length;
  const context = await browser.newContext({
    baseURL,
    viewport: { width: 1600, height: 1000 },
    deviceScaleFactor: 1,
  });
  try {
    const page = await context.newPage();
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(`/tests/fixtures/engine.html?renderer=${backend}`);
    await page.evaluate(
      async ({ game, backend }) => {
        const runtimePath = "/src/engine/runtime.ts",
          scenePath = "/src/engine/scene.ts",
          tuningPath = "/src/stores/visualTuningStore.ts";
        const [{ startEngine }, { toSceneSnapshot }, { DEFAULT_VISUAL_TUNING: look }] =
          await Promise.all([import(runtimePath), import(scenePath), import(tuningPath)]);
        const host = document.createElement("div");
        host.style.cssText = "position:fixed;inset:0";
        document.body.append(host);
        const probe = {
          runtime: null as unknown as Runtime,
          failure: "",
          ready: false,
        };
        Reflect.set(window, "populatedLodProbe", probe);
        probe.runtime = startEngine(
          host,
          (status: { phase: string; message: string }) => {
            probe.ready = status.phase === "ready";
            if (status.phase === "error") {
              probe.failure = status.message;
            }
          },
          backend,
        );
        probe.runtime.setWorldLook({
          bloom: look.bloom,
          bloomThreshold: look.bloomThreshold,
          vignette: look.vignette,
        });
        probe.runtime.setScene(toSceneSnapshot(game, null), "snapshot");
      },
      { game, backend },
    );
    const settled = () =>
      page.waitForFunction(
        (count) => {
          const p = Reflect.get(window, "populatedLodProbe") as Probe;
          if (p.failure) {
            throw Error(p.failure);
          }
          const kit = p.runtime.sceneStats()?.kit;
          if (kit && kit.retainedBatches > 4) {
            throw Error("LOD replacement batches exceeded their residency limit");
          }
          return p.ready && kit?.tiles === count && kit.ready && kit.batched && kit.pending === 0;
        },
        count,
        { timeout: 65_000 },
      );
    await settled();
    for (const delta of [-2.15, 2.95, -2.95]) {
      await page.evaluate((delta) => {
        const p = Reflect.get(window, "populatedLodProbe") as Probe;
        Reflect.set(window, "lodBatchStart", p.runtime.sceneStats()!.step);
        p.runtime.camera(delta);
      }, delta);
      // Give the smoothed camera time to cross LOD thresholds before checking
      // completion; the pre-zoom batch may still be ready on the first frame.
      await page.waitForFunction(() => {
        const p = Reflect.get(window, "populatedLodProbe") as Probe;
        if (p.failure) {
          throw Error(p.failure);
        }
        return p.runtime.sceneStats()!.step > Reflect.get(window, "lodBatchStart") + 90;
      });
      await settled();
    }
    const greenery = tiles.find((tile) => tile.occupiedBy?.type === "greenery-tile")!;
    for (const temperature of [8, -30, 8]) {
      game.globalParameters.temperature = temperature;
      game.globalParameters.oxygen = temperature === 8 ? 14 : 0;
      await page.evaluate(async (game) => {
        const scenePath = "/src/engine/scene.ts";
        const { toSceneSnapshot } = await import(scenePath);
        (Reflect.get(window, "populatedLodProbe") as Probe).runtime.setScene(
          toSceneSnapshot(game, null),
          "live",
        );
      }, game);
      await page.waitForFunction(
        ({ q, r, temperature }) => {
          const p = Reflect.get(window, "populatedLodProbe") as Probe;
          if (p.failure) {
            throw Error(p.failure);
          }
          const trees = p.runtime
            .sceneStats()
            ?.kit.sample.find((plot) => plot.coordinate[0] === q && plot.coordinate[1] === r)
            ?.assets.filter((asset) => asset.startsWith("tree_"));
          if (!trees?.length) {
            return false;
          }
          const broadleaf = trees.some(
            (asset) => !["tree_pine", "tree_spruce", "tree_fir"].includes(asset),
          );
          return broadleaf === (temperature === 8);
        },
        { ...greenery.coordinates, temperature },
        { timeout: 65_000 },
      );
      await settled();
    }
    // This board uses shared kit materials across every building and LOD.
    // Uploading the per-file glTF materials again pushes it above 3,600.
    const resources = await page.evaluate(() => {
      const p = Reflect.get(window, "populatedLodProbe") as Probe;
      const { gpuMaterials, encodedKitBytes } = p.runtime.assetStats()!;
      return { gpuMaterials, encodedKitBytes };
    });
    expect(resources.gpuMaterials).toBeGreaterThan(0);
    expect(resources.gpuMaterials).toBeLessThan(1024);
    expect(resources.encodedKitBytes).toBe(0);
    expect(errors).toEqual([]);
    await page.evaluate(() =>
      (Reflect.get(window, "populatedLodProbe") as Probe).runtime.dispose(),
    );
  } finally {
    await context.close();
  }
});

test("keeps the mohole visible through every submitted LOD fade frame", async ({
  browser,
  baseURL,
}) => {
  test.skip(!test.info().project.name.startsWith("engine"));
  test.setTimeout(180_000);
  const backend = test.info().project.name === "engine-webgl2" ? "webgl2" : "webgpu";
  const game = sceneGame("excavation-lod-depth");
  game.globalParameters.temperature = 8;
  game.globalParameters.oxygen = 14;
  game.globalParameters.oceans = 9;
  game.currentPlayer.pendingTileSelection = undefined;
  for (const [q, r, type] of [
    [0, 0, "mohole-tile"],
    [-1, 0, "mining-tile"],
    [0, 1, "city-tile"],
    [1, 0, "greenery-tile"],
  ] as const) {
    const tile = game.board.tiles.find((t) => t.coordinates.q === q && t.coordinates.r === r)!;
    tile.occupiedBy = { type, tags: [] };
    setTileAppearance(tile, 38);
    if (q === 0 && r === 1) {
      tile.visual = {
        seed: 38,
        request: { kind: "site", site: "lava-tube-settlement" },
      };
    }
  }
  const context = await browser.newContext({
    baseURL,
    viewport: { width: 1600, height: 1000 },
    deviceScaleFactor: 1,
  });
  try {
    await context.addInitScript(() => {
      localStorage.setItem(
        "openmars.graphics.settings",
        JSON.stringify({
          textureQuality: "high",
          renderScale: 1,
          antialiasing: true,
          effects: "high",
          frameLimit: 0,
          backgroundBrightness: 0.3,
        }),
      );
      localStorage.setItem(
        "openmars.camera.settings",
        JSON.stringify({
          orbitSensitivity: 1,
          zoomSensitivity: 1,
          smoothing: 0.18,
          reverseZoom: false,
        }),
      );
      const native = window.requestAnimationFrame.bind(window);
      const callbacks = new Map<number, FrameRequestCallback>();
      let next = 0,
        paused = false,
        clock = 0;
      let device: GPUDevice | undefined;
      const schedule = (key: number) =>
        native((time) => {
          clock = time;
          const callback = callbacks.get(key);
          if (!paused && callback) {
            callbacks.delete(key);
            callback(time);
          }
        });
      window.requestAnimationFrame = (callback) => {
        const key = ++next;
        callbacks.set(key, callback);
        if (!paused) {
          schedule(key);
        }
        return key;
      };
      window.cancelAnimationFrame = (key) => {
        callbacks.delete(key);
      };
      if (typeof GPUAdapter !== "undefined") {
        const request = GPUAdapter.prototype.requestDevice;
        GPUAdapter.prototype.requestDevice = async function (descriptor) {
          device = await request.call(this, descriptor);
          return device;
        };
      }
      Reflect.set(window, "lodStepper", {
        pause() {
          paused = true;
        },
        async step() {
          clock += 1000 / 60;
          const batch = [...callbacks.values()];
          callbacks.clear();
          for (const callback of batch) {
            callback(clock);
          }
          if (device) {
            await device.queue.onSubmittedWorkDone();
          } else {
            document.querySelector("canvas")?.getContext("webgl2")?.finish();
          }
        },
        resume() {
          paused = false;
          for (const key of callbacks.keys()) {
            schedule(key);
          }
        },
      });
    });
    const page = await context.newPage();
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(`/tests/fixtures/engine.html?renderer=${backend}`);
    await page.evaluate(
      async ({ game, backend }) => {
        const runtimePath = "/src/engine/runtime.ts",
          scenePath = "/src/engine/scene.ts",
          tuningPath = "/src/stores/visualTuningStore.ts";
        const [{ startEngine }, { toSceneSnapshot }, { DEFAULT_VISUAL_TUNING: look }] =
          await Promise.all([import(runtimePath), import(scenePath), import(tuningPath)]);
        const host = document.createElement("div");
        host.style.cssText = "position:fixed;inset:0";
        document.body.append(host);
        const probe = {
          runtime: null as unknown as Runtime,
          failure: "",
          ready: false,
        };
        Reflect.set(window, "lodProbe", probe);
        probe.runtime = startEngine(
          host,
          (status: { phase: string; message: string }) => {
            probe.ready = status.phase === "ready";
            if (status.phase === "error") {
              probe.failure = status.message;
            }
          },
          backend,
        );
        probe.runtime.setWorldLook({
          bloom: look.bloom,
          bloomThreshold: look.bloomThreshold,
          vignette: look.vignette,
        });
        probe.runtime.setScene(toSceneSnapshot(game, null), "snapshot");
        probe.runtime.setPerformanceActive(true);
      },
      { game, backend },
    );
    await page.waitForFunction(
      () => {
        const p = Reflect.get(window, "lodProbe") as Probe;
        if (p.failure) {
          throw Error(p.failure);
        }
        const kit = p.runtime.sceneStats()?.kit;
        return (
          p.ready &&
          kit?.tiles === 4 &&
          kit.ready &&
          kit.batched &&
          !p.runtime.assetStats()?.settling
        );
      },
      undefined,
      { timeout: 65_000 },
    );
    await page.evaluate(() => (Reflect.get(window, "lodProbe") as Probe).runtime.camera(1.5));
    await page.waitForTimeout(2000);
    await page.evaluate(() => (Reflect.get(window, "lodStepper") as Stepper).pause());
    await page.waitForTimeout(50);
    let previous = await page.evaluate(
      () => (Reflect.get(window, "lodProbe") as Probe).runtime.performance()!.submittedFrames,
    );
    let inspected = 0;
    const levels = new Set<number>();
    for (let frame = 0; frame < 72; frame++) {
      if (frame === 4 || frame === 48) {
        await page.evaluate(() => (Reflect.get(window, "lodProbe") as Probe).runtime.camera(-3.3));
      }
      if (frame === 26) {
        await page.evaluate(() => (Reflect.get(window, "lodProbe") as Probe).runtime.camera(3.3));
      }
      const state = await page.evaluate(async (previous) => {
        const p = Reflect.get(window, "lodProbe") as Probe;
        // WebGL completion polling may need an idle RAF before another frame
        // is admitted. Capture every submission, not every browser callback.
        for (let attempt = 0; attempt < 16; attempt++) {
          await (Reflect.get(window, "lodStepper") as Stepper).step();
          await new Promise((resolve) => setTimeout(resolve, 0));
          if (p.runtime.performance()!.submittedFrames !== previous) {
            break;
          }
        }
        if (p.failure) {
          throw Error(p.failure);
        }
        return {
          scene: p.runtime.sceneStats()!,
          frames: p.runtime.performance()!.submittedFrames,
        };
      }, previous);
      expect(state.frames).toBe(previous + 1);
      previous = state.frames;
      for (const level of state.scene.kit.sample.find((t) => t.assets[0] === "mohole")!.lods) {
        levels.add(level);
      }
      if (state.scene.camera.distance > 2.45 || !state.scene.kit.lodFading) {
        continue;
      }
      const png = await page.screenshot();
      const { data, info } = await sharp(png)
        .removeAlpha()
        .raw()
        .toBuffer({ resolveWithObject: true });
      let total = 0,
        black = 0;
      // Benches surround the vent. Exclude the bridge, central lava and deck.
      for (let y = 250; y < 750; y++) {
        for (let x = 550; x < 1050; x++) {
          const dx = x - 800,
            dy = y - 500,
            radius = dx * dx + dy * dy;
          if (radius <= 10_000 || radius >= 50_000 || Math.abs(dy + 0.75 * dx) <= 35) {
            continue;
          }
          total++;
          const offset = (y * info.width + x) * info.channels;
          if (Math.max(data[offset], data[offset + 1], data[offset + 2]) < 6) {
            black++;
          }
        }
      }
      if (black / total >= 0.75) {
        await test.info().attach(`missing-benches-frame-${frame}`, {
          body: png,
          contentType: "image/png",
        });
      }
      expect(black / total, `shaft benches disappeared during fade frame ${frame}`).toBeLessThan(
        0.75,
      );
      inspected++;
    }
    expect(levels.has(0) && levels.has(1)).toBe(true);
    expect(inspected).toBeGreaterThan(2);
    expect(errors).toEqual([]);
    await page.evaluate(() => {
      (Reflect.get(window, "lodProbe") as Probe).runtime.dispose();
      (Reflect.get(window, "lodStepper") as Stepper).resume();
    });
  } finally {
    await context.close();
  }
});
