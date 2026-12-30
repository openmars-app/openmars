import { installBatches } from "./boardDownloads";
import { assetVariant } from "@/assets";
import { AssetByteCache } from "./assetCache";
import { ASSET_CACHE_BUDGETS, TEXTURE_LIMITS } from "./graphics";
import { useGraphicsSettingsStore } from "../stores/graphicsSettingsStore";
import {
  rendererAssets,
  MAX_ASSET_FILE_BYTES,
  DISPLAY_SKY_FILE_BYTES,
  type AssetDemand,
} from "./scene.generated";

const downloads = new AssetByteCache();

export function invalidateWorldAssets() {
  downloads.clear();
}

export function worldFiles(maxTextureSize: number) {
  const quality = useGraphicsSettingsStore.getState().settings.textureQuality;
  const textureLimit = TEXTURE_LIMITS[quality];
  return rendererAssets.map((requirement) => {
    const { id } = requirement;
    let pixels =
      requirement.pixels > 0
        ? Math.min(requirement.pixels, maxTextureSize)
        : Math.min(maxTextureSize, 4096);
    if (id.startsWith("textures/planets/")) {
      pixels = Math.min(pixels, textureLimit);
    }
    if (id === "textures/skyboxes/starmap") {
      pixels = Math.min(maxTextureSize, textureLimit / 2);
    }
    if (requirement.arrayLayers > 0) {
      pixels = Math.min(maxTextureSize, textureLimit / 4);
    }
    return {
      id,
      cache: requirement.cache,
      limit: id === "textures/skyboxes/starmap" ? DISPLAY_SKY_FILE_BYTES : MAX_ASSET_FILE_BYTES,
      ...assetVariant(id, pixels),
    };
  });
}

/** Identities and prepared files come from the existing catalog, never copied URLs. */
export async function loadWorldAssets(
  demand: AssetDemand,
  signal: AbortSignal,
  maxTextureSize: number,
  progress: (message: string, loaded: number, total: number | null) => void,
  install: (id: string, filename: string, bytes: Uint8Array) => void,
  staged?: Cache,
) {
  if (
    demand.assets.length > rendererAssets.length ||
    new Set(demand.assets.map((a) => a.id)).size !== demand.assets.length
  ) {
    throw new Error("Invalid renderer asset request");
  }
  const quality = useGraphicsSettingsStore.getState().settings.textureQuality;
  downloads.setCapacity(ASSET_CACHE_BUDGETS[quality]);
  const available = worldFiles(maxTextureSize);
  const files = demand.assets.map((requested) => {
    const asset = available.find(({ id }) => id === requested.id);
    if (!asset) throw new Error("Unknown renderer asset request");
    return asset;
  });
  const total = files.reduce((sum, file) => sum + file.bytes, 0);
  let loaded = 0;
  let installed = 0;
  await installBatches(
    files,
    (file) => {
      let previous = 0;
      return downloads.load(
        file.url,
        signal,
        file.cache,
        (current) => {
          loaded += current - previous;
          previous = current;
          progress(`Loading world assets ${installed + 1}/${files.length}`, loaded, total);
        },
        { limit: file.limit, staged, expectedBytes: file.bytes },
      );
    },
    (file, bytes) => {
      signal.throwIfAborted();
      install(file.id, new URL(file.url).pathname.split("/").at(-1)!, bytes);
      installed++;
    },
  );
}
