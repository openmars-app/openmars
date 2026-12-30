import { expect, test } from "bun:test";
import { AssetByteCache } from "../../src/engine/assetCache";
import { MAX_ASSET_FILE_BYTES } from "../../src/engine/scene.generated";

test("per-asset limits apply to headers, streamed bytes and cached entries", async () => {
  const signal = new AbortController().signal;
  const bytes = new Uint8Array([1, 2, 3, 4, 5]);
  for (const declared of [true, false]) {
    const cache = new AssetByteCache(
      16,
      async () =>
        new Response(bytes, declared ? { headers: { "content-length": "5" } } : undefined),
    );
    await expect(cache.load("sky", signal, true, () => {}, { limit: 4 })).rejects.toThrow(
      "download limit",
    );
    expect(await cache.load("sky", signal, true, () => {}, { limit: 6 })).toEqual(bytes);
    await expect(cache.load("sky", signal, true, () => {}, { limit: 4 })).rejects.toThrow(
      "download limit",
    );
  }
});

test("gateway downloads compare the decoded body with its asset size", async () => {
  const bytes = new Uint8Array(697);
  const headers = new Headers({ "content-length": "426" });
  const cache = new AssetByteCache(0, async () => {
    // The browser decodes the body even when CORS hides Content-Encoding.
    return Object.defineProperty(new Response(bytes, { headers }), "type", { value: "cors" });
  });
  const signal = new AbortController().signal;
  const load = (limit = 697) => cache.load("material", signal, false, () => {}, { limit });
  expect(await load()).toEqual(bytes);
  await expect(load(696)).rejects.toThrow("download limit");
  headers.set("x-asset-size", "697");
  expect(await load()).toEqual(bytes);
  headers.set("x-asset-size", "698");
  await expect(load(700)).rejects.toThrow("incomplete");
});

test("world downloads measure bytes and reuse only completed cache entries", async () => {
  let requests = 0;
  const cache = new AssetByteCache(8, async () => {
    requests++;
    return new Response(new Uint8Array([1, 2, 3]), { headers: { "content-length": "3" } });
  });
  const progress: number[] = [];
  const signal = new AbortController().signal;
  expect(await cache.load("model", signal, true, (loaded) => progress.push(loaded))).toEqual(
    new Uint8Array([1, 2, 3]),
  );
  await cache.load("model", signal, true, () => {});
  expect(requests).toBe(1);
  expect(progress).toEqual([0, 3, 3]);
});

test("failed downloads retry, cancellation prevents publication, and memory is bounded", async () => {
  let requests = 0;
  const cache = new AssetByteCache(4, async () => {
    requests++;
    return new Response(new Uint8Array([1, 2, 3]), { status: requests === 1 ? 503 : 200 });
  });
  const signal = new AbortController().signal;
  await expect(cache.load("a", signal, true, () => {})).rejects.toThrow("503");
  const cancelled = new AbortController();
  await expect(cache.load("a", cancelled.signal, true, () => cancelled.abort())).rejects.toThrow();
  await cache.load("a", signal, true, () => {});
  await cache.load("b", signal, true, () => {});
  await cache.load("a", signal, true, () => {});
  expect(requests).toBe(5);
});

test("refuses oversized and truncated responses", async () => {
  const signal = new AbortController().signal;
  for (const length of [String(MAX_ASSET_FILE_BYTES + 1), "5"]) {
    const cache = new AssetByteCache(
      8,
      async () =>
        new Response(new Uint8Array([1]), {
          headers: { "content-length": length },
        }),
    );
    await expect(cache.load("bad", signal, true, () => {})).rejects.toThrow();
  }
});

test("uncached downloads do not displace retained entries", async () => {
  let requests = 0;
  const cache = new AssetByteCache(4, async () => {
    requests++;
    return new Response(new Uint8Array([1, 2, 3]));
  });
  const signal = new AbortController().signal;
  await cache.load("board", signal, true, () => {});
  await cache.load("closeup", signal, false, () => {});
  await cache.load("closeup", signal, false, () => {});
  await cache.load("board", signal, true, () => {});
  expect(requests).toBe(3);
});

test("shrinking the cache releases older entries immediately and respects later growth", async () => {
  let requests = 0;
  const cache = new AssetByteCache(8, async () => {
    requests++;
    return new Response(new Uint8Array([1, 2, 3, 4]));
  });
  const signal = new AbortController().signal;
  const load = (url: string) => cache.load(url, signal, true, () => {});
  await load("a");
  await load("b");
  await load("a");
  cache.setCapacity(4);
  await load("a");
  expect(requests).toBe(2);
  cache.setCapacity(8);
  await load("b");
  await load("a");
  await load("b");
  expect(requests).toBe(3);
  cache.setCapacity(0);
  await load("a");
  await load("a");
  expect(requests).toBe(5);
  for (const invalid of [-1, NaN, Infinity, 1.5]) {
    expect(() => cache.setCapacity(invalid)).toThrow("Invalid asset cache capacity");
  }
});

test("a downgrade during a download cannot repopulate an oversized cache entry", async () => {
  let requests = 0;
  const cache = new AssetByteCache(8, async () => {
    requests++;
    return new Response(new Uint8Array([1, 2, 3, 4]));
  });
  const signal = new AbortController().signal;
  await cache.load("a", signal, true, () => cache.setCapacity(2));
  await cache.load("a", signal, true, () => {});
  expect(requests).toBe(2);
});

// Every resident destination uses the same generated format contract.
test("renderer declarations match every generated asset format", async () => {
  const { rendererAssets } = await import("../../src/engine/scene.generated");
  const { assets } = await import("../../src/assets/generated/registry");
  for (const requirement of rendererAssets) {
    const asset = assets[requirement.id as keyof typeof assets];
    expect(asset).toBeDefined();
    for (const variant of asset.variants)
      expect(variant.url.endsWith(requirement.extension)).toBe(true);
  }
});

test("the renderer consumes staged bytes and retries missing or truncated entries", async () => {
  const requests: string[] = [];
  const removed: string[] = [];
  const signal = new AbortController().signal;
  const staged = {
    match: async (url: string) => {
      if (url === "missing") return undefined;
      return new Response(new Uint8Array(url === "bad" ? [1] : [1, 2]));
    },
    delete: async (url: string) => removed.push(url),
  } as unknown as Cache;
  const cache = new AssetByteCache(0, async (url) => {
    requests.push(url);
    return new Response(new Uint8Array([3, 4]));
  });
  const load = (url: string) =>
    cache.load(url, signal, false, () => {}, { limit: 8, staged, expectedBytes: 2 });
  expect(await load("good")).toEqual(new Uint8Array([1, 2]));
  expect(await load("missing")).toEqual(new Uint8Array([3, 4]));
  expect(await load("bad")).toEqual(new Uint8Array([3, 4]));
  expect(requests).toEqual(["missing", "bad"]);
  expect(removed).toEqual(["bad"]);
});

test("kit reads overlap while installation keeps catalog order and bounds buffered bytes", async () => {
  const { installBatches } = await import("../../src/engine/boardDownloads");
  const sizes = [4, 4, 4, 1, 18, 1, 1, 1, 1, 1, 1, 1];
  const files = sizes.map((size, id) => ({ url: String(id), bytes: size * 1024 * 1024 }));
  const installed: string[] = [];
  let outstanding = 0;
  let buffered = 0;
  let peak = 0;
  await installBatches(
    files,
    async ({ bytes }) => {
      peak = Math.max(peak, ++outstanding);
      buffered += bytes;
      expect(buffered).toBeLessThanOrEqual(Math.max(12 * 1024 * 1024, bytes));
      return new Uint8Array();
    },
    ({ url, bytes }) => {
      buffered -= bytes;
      outstanding--;
      installed.push(url);
    },
  );
  expect(peak).toBe(6);
  expect(installed).toEqual(files.map((file) => file.url));
});
