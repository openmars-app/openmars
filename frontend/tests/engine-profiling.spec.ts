import { devices, expect, test, type Page } from "@playwright/test";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import type { ProfileRecorder } from "../src/engine/profileRecorder";

type Trace = ReturnType<ProfileRecorder["export"]>;
test.beforeEach(() => test.skip(!test.info().project.name.startsWith("engine")));
test.use({ actionTimeout: 15_000, trace: { mode: "retain-on-failure", screenshots: false } });

async function mountPanel(page: Page) {
  await page.evaluate(async () => {
    const module = "/tests/fixtures/profiler.ts";
    const { mountProfilerFixture } = await import(/* @vite-ignore */ module);
    mountProfilerFixture();
  });
  await expect(page.getByRole("dialog", { name: "Performance", exact: true })).toBeVisible();
}

async function recorder(page: Page) {
  return page.evaluate(async () => {
    const module = "/src/stores/engineProfilerStore.ts";
    const { useEngineProfilerStore } = await import(/* @vite-ignore */ module);
    const state = useEngineProfilerStore.getState();
    return {
      phase: state.phase,
      armed: state.armed,
      error: state.error,
      durationMs: state.durationMs,
    };
  });
}

async function recordedTrace(page: Page): Promise<Trace> {
  return page.evaluate(async () => {
    const module = "/src/engine/profiler.ts";
    const { engineProfiler } = await import(/* @vite-ignore */ module);
    return engineProfiler.export();
  });
}

const nativeSpans = (trace: Trace) =>
  trace.traceEvents.filter((event) => event.cat === "native.cpu" && event.ph === "X");

async function downloadTrace(page: Page, filename: string): Promise<Trace> {
  const downloaded = page.waitForEvent("download");
  await page
    .getByRole("region", { name: "Profiler", exact: true })
    .getByRole("button", { name: "Download", exact: true })
    .click();
  const download = await downloaded;
  expect(download.suggestedFilename()).toMatch(/^openmars-trace-.*\.json$/);
  await download.saveAs(filename);
  const trace = JSON.parse(await readFile(filename, "utf8")) as Trace;
  expect(trace.displayTimeUnit).toBe("ms");
  expect(trace.capture.version).toBe(2);
  expect(trace.capture.durationMs).toBeGreaterThan(0);
  expect(trace.capture.dropped).toBeGreaterThanOrEqual(0);
  expect(trace.capture.summary.worstCpuFrameMs).toBeGreaterThanOrEqual(0);
  expect(trace.capture.summary.longestFrameGapMs).toBeGreaterThan(0);
  expect(trace.capture.summary.hottestStage).toBeTruthy();
  expect(trace.capture.summary.hottestStageMs).toBeGreaterThanOrEqual(0);
  expect(trace.traceEvents.some((event) => event.name === "capture.start")).toBe(true);
  expect(trace.traceEvents.some((event) => event.name === "capture.stop")).toBe(true);
  const spans = nativeSpans(trace);
  expect(spans.length).toBeGreaterThan(0);
  for (const event of spans) {
    expect(Number.isFinite(event.ts)).toBe(true);
    expect(Number.isFinite(event.dur)).toBe(true);
    expect(event.dur).toBeGreaterThanOrEqual(0);
  }
  return trace;
}

for (const [layout, viewport] of [
  ["desktop", { width: 1280, height: 720 }],
  ["iphone", { width: 844, height: 390 }],
  ["android", { width: 915, height: 412 }],
] as const) {
  test(`records and exports Native work with compact profiler controls on ${layout}`, async ({
    browser,
    baseURL,
  }) => {
    test.setTimeout(150_000);
    const backend = test.info().project.name === "engine-webgl2" ? "webgl2" : "webgpu";
    const profile =
      layout === "desktop"
        ? {}
        : devices[layout === "iphone" ? "iPhone 14 landscape" : "Pixel 7 landscape"];
    const context = await browser.newContext({
      ...profile,
      baseURL,
      viewport,
      reducedMotion: "reduce",
    });
    const page = await context.newPage();
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    const directory = path.resolve("../tmp/bevy-scaffold");
    await mkdir(directory, { recursive: true });
    const prefix = path.join(directory, `profiler-ui-${backend}-${layout}`);
    try {
      await page.goto(`/dev/engine?renderer=${backend}${layout === "desktop" ? "" : "&compact"}`);
      await expect(page.locator("[data-engine-state]")).toHaveAttribute(
        "data-engine-state",
        "ready",
        { timeout: 90_000 },
      );
      await expect(page.locator("canvas")).toHaveCount(1);
      await mountPanel(page);
      const profiler = page.getByRole("region", { name: "Profiler", exact: true });
      const record = profiler.getByRole("button", { name: "Record 10s", exact: true });
      const download = profiler.getByRole("button", { name: "Download", exact: true });
      const nextReload = profiler.getByRole("button", { name: "Next reload", exact: true });
      await expect(download).toBeDisabled();
      await expect(nextReload).toHaveAttribute("aria-pressed", "false");
      for (const control of [record, download, nextReload]) {
        // oxlint-disable-next-line no-await-in-loop -- Each control must be measured in the viewport.
        const bounds = await control.boundingBox();
        expect(bounds).not.toBeNull();
        expect(bounds!.height).toBeGreaterThanOrEqual(44);
        expect(bounds!.width).toBeGreaterThanOrEqual(44);
        expect(bounds!.x).toBeGreaterThanOrEqual(0);
        expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(viewport.width);
        expect(bounds!.y + bounds!.height).toBeLessThanOrEqual(viewport.height);
      }
      await record.focus();
      await expect(record).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(profiler.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
      await expect(download).toBeDisabled();
      await expect
        .poll(async () => nativeSpans(await recordedTrace(page)).length, { timeout: 8000 })
        .toBeGreaterThan(0);
      expect((await recorder(page)).durationMs).toBe(10_000);
      await page.screenshot({ path: `${prefix}-recording.png` });

      const beforeClose = nativeSpans(await recordedTrace(page)).length;
      await page.getByRole("button", { name: "Close Performance", exact: true }).click();
      await expect(page.getByRole("dialog", { name: "Performance", exact: true })).toHaveCount(0);
      await expect
        .poll(async () => nativeSpans(await recordedTrace(page)).length, { timeout: 4000 })
        .toBeGreaterThan(beforeClose);
      expect((await recorder(page)).phase).toBe("recording");
      await page.getByRole("button", { name: "Open performance", exact: true }).click();
      await profiler.getByRole("button", { name: "Stop", exact: true }).click();
      await expect(download).toBeEnabled();
      expect((await recorder(page)).phase).toBe("ready");
      const manual = await downloadTrace(page, `${prefix}-manual.json`);
      expect(manual.capture.mode).toBe("manual");
      expect(manual.traceEvents.some((event) => event.name === "native.readiness")).toBe(false);
      await expect(profiler.getByText("Worst CPU frame", { exact: true })).toBeVisible();
      await expect(profiler.getByText("Longest frame gap", { exact: true })).toBeVisible();
      await expect(profiler.getByText("Main stage", { exact: true })).toBeVisible();
      await page.screenshot({ path: `${prefix}-ready.png` });

      const origin = await page.evaluate(() => performance.timeOrigin);
      await nextReload.click();
      await expect(nextReload).toHaveAttribute("aria-pressed", "true");
      expect(await page.evaluate(() => performance.timeOrigin)).toBe(origin);
      expect((await recorder(page)).phase).toBe("ready");
      await page.reload();
      await expect(page.locator("[data-engine-state]")).toHaveAttribute(
        "data-engine-state",
        "ready",
        { timeout: 90_000 },
      );
      await mountPanel(page);
      await expect(nextReload).toHaveAttribute("aria-pressed", "false");
      expect((await recorder(page)).durationMs).toBe(30_000);
      await expect
        .poll(async () => nativeSpans(await recordedTrace(page)).length)
        .toBeGreaterThan(0);
      await profiler.getByRole("button", { name: "Stop", exact: true }).click();
      const reloaded = await downloadTrace(page, `${prefix}-reload.json`);
      expect(reloaded.capture.mode).toBe("reload");
      expect(reloaded.traceEvents.some((event) => event.name === "wasm.download")).toBe(true);
      expect(reloaded.traceEvents.some((event) => event.name === "engine.create")).toBe(true);
      expect(reloaded.traceEvents.some((event) => event.name === "native.readiness")).toBe(true);
      expect((await recorder(page)).error).toBeNull();
      expect(errors).toEqual([]);
    } finally {
      if (!page.isClosed()) {
        await page
          .evaluate(async () => {
            const module = "/src/engine/profiler.ts";
            const { engineProfiler } = await import(/* @vite-ignore */ module);
            engineProfiler.clear();
            const fixture = "/tests/fixtures/profiler.ts";
            const { unmountProfilerFixture } = await import(/* @vite-ignore */ fixture);
            unmountProfilerFixture();
          })
          .catch(() => {});
      }
      await context.close();
    }
  });
}

test("keeps a failed startup trace downloadable from the renderer error", async ({ page }) => {
  const backend = test.info().project.name === "engine-webgl2" ? "webgl2" : "webgpu";
  await page.addInitScript(() => sessionStorage.setItem("openmars.profile-next-reload", "1"));
  await page.route("**/*.wasm*", (route) => route.abort("failed"));
  await page.goto(`/dev/engine?renderer=${backend}`);
  await expect(page.getByRole("heading", { name: "Unable to start the renderer" })).toBeVisible();
  const download = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download trace", exact: true }).click();
  const target = path.resolve(`../tmp/bevy-scaffold/profiler-error-${backend}.json`);
  await (await download).saveAs(target);
  const trace = JSON.parse(await readFile(target, "utf8")) as Trace;
  expect(trace.traceEvents.some((event) => event.name === "renderer.failure")).toBe(true);
  expect(trace.traceEvents.some((event) => event.name === "capture.stop")).toBe(true);
  await page.screenshot({
    path: path.resolve(`../tmp/bevy-scaffold/profiler-error-${backend}.png`),
  });
});

test("keeps native preparation details when a world asset fails", async ({ page }) => {
  test.setTimeout(90_000);
  const renderer = test.info().project.name === "engine-webgl2" ? "webgl2" : "webgpu";
  await page.route("**/*.glb*", (route) => route.abort("failed"));
  await page.goto("/tests/fixtures/engine.html");
  const trace = (await page.evaluate(async (renderer) => {
    const rp = "/src/engine/runtime.ts",
      sp = "/src/engine/scene.ts",
      fp = "/tests/fixtures/scene.ts",
      pp = "/src/engine/profiler.ts";
    const [{ startEngine }, { toSceneSnapshot }, { sceneGame }, { engineProfiler }] =
      await Promise.all([import(rp), import(sp), import(fp), import(pp)]);
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;inset:0";
    document.body.append(host);
    let ready = () => {},
      failed = () => {};
    const started = new Promise<void>((resolve) => {
      ready = resolve;
    });
    const failure = new Promise<void>((resolve) => {
      failed = resolve;
    });
    const runtime = startEngine(
      host,
      (status: { phase: string }) => {
        if (status.phase === "ready") ready();
        if (status.phase === "error") failed();
      },
      renderer,
    );
    try {
      await started;
      engineProfiler.start("manual");
      runtime.setScene(toSceneSnapshot(sceneGame("asset-failure-details"), null), "snapshot");
      await failure;
      return engineProfiler.export();
    } finally {
      runtime.dispose();
      engineProfiler.stop();
      host.remove();
    }
  }, renderer)) as Trace;
  const failure = trace.traceEvents.find((event) => event.name === "renderer.failure");
  expect(failure?.args?.backend).toBe(renderer);
  expect(failure?.args?.nativePreparation).not.toBe("unavailable");
  expect(typeof failure?.args?.nativeAssets).toBe("string");
  const assets = JSON.parse(String(failure!.args!.nativeAssets));
  expect(assets).toHaveProperty("activeCameras");
  await writeFile(
    path.resolve(`../tmp/bevy-scaffold/profiler-world-error-${renderer}.json`),
    JSON.stringify(trace),
  );
});
