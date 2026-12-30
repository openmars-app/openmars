export interface BoardFile {
  url: string;
  bytes: number;
}

const BOARD_CACHE = "openmars-board";
const PARALLEL_DOWNLOADS = 6;
const INSTALL_BUFFER_BYTES = 12 * 1024 * 1024;

/** A direct game link can reuse the previous visit without prefetching optional files. */
export async function previousBoardCache() {
  try {
    if (await caches.has(BOARD_CACHE)) return await caches.open(BOARD_CACHE);
  } catch {
    // Cache Storage is optional.
  }
  return undefined;
}

/** Only stage encoded responses. Reading them into JS or Bevy here would stall the menu. */
export async function downloadBoard(
  files: BoardFile[],
  signal: AbortSignal,
  progress: (fraction: number) => void,
): Promise<Cache | undefined> {
  const unique = new Map(files.map((file) => [file.url, file]));
  let cache: Cache;
  let existing: Set<string>;
  try {
    cache = await caches.open(BOARD_CACHE);
    existing = new Set((await cache.keys()).map((request) => request.url));
    // The URLs are content-hashed. Drop obsolete versions and quality variants.
    for (const url of existing) {
      if (signal.aborted) return;
      if (!unique.has(url)) {
        await cache.delete(url);
      }
    }
  } catch {
    // Insecure origins and private browsing can disable Cache Storage.
    return undefined;
  }

  let loaded = 0;
  let total = 0;
  const missing: BoardFile[] = [];
  for (const file of unique.values()) {
    total += file.bytes;
    if (existing.has(file.url)) {
      loaded += file.bytes;
    } else {
      missing.push(file);
    }
  }
  if (!missing.length || signal.aborted) return cache;
  let percent = Math.floor((loaded * 100) / total);
  progress(percent / 100);
  let index = 0;
  const worker = async () => {
    while (index < missing.length && !signal.aborted) {
      const file = missing[index++];
      try {
        const response = await fetch(file.url, {
          signal: AbortSignal.any([signal, AbortSignal.timeout(60_000)]),
          priority: "low",
        });
        if (
          response.status !== 200 ||
          response.headers.get("content-type")?.includes("text/html")
        ) {
          await response.body?.cancel();
          continue;
        }
        await cache.put(file.url, response);
        loaded += file.bytes;
        const current = Math.floor((loaded * 100) / total);
        if (!signal.aborted && current !== percent) {
          percent = current;
          progress(percent / 100);
        }
      } catch {
        // Stop speculative work on storage or network failure. Missing files
        // still go through the normal, validated loader when a game needs them.
        index = missing.length;
      }
    }
  };
  await Promise.all(Array.from({ length: PARALLEL_DOWNLOADS }, worker));
  return cache;
}

/** Preserve native install order. A large texture always occupies a batch by itself. */
export async function installBatches<T extends BoardFile>(
  files: T[],
  load: (file: T) => Promise<Uint8Array>,
  install: (file: T, bytes: Uint8Array) => void,
) {
  let index = 0;
  while (index < files.length) {
    const start = index;
    let size = 0;
    while (index < files.length && index - start < PARALLEL_DOWNLOADS) {
      if (index > start && size + files[index].bytes > INSTALL_BUFFER_BYTES) break;
      size += files[index++].bytes;
    }
    const batch = files.slice(start, index);
    const buffers = await Promise.all(batch.map(load));
    for (const [offset, file] of batch.entries()) {
      install(file, buffers[offset]);
    }
  }
}
