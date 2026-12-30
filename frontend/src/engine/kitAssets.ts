import { assets } from "../assets/generated/registry";
import { assetVariant, type AssetId } from "../assets";
import { AssetByteCache } from "./assetCache";
import { installBatches } from "./boardDownloads";

const downloads = new AssetByteCache(0);

function rank(id: string) {
  if (id === "catalog/kit") return 0;
  if (id.startsWith("textures/")) return 1;
  if (id.startsWith("materials/")) return 2;
  return 3;
}

export function kitFiles() {
  return (Object.keys(assets) as AssetId[])
    .filter(
      (id) =>
        id === "catalog/kit" ||
        /^(models|materials|textures)\/kit\//.test(id) ||
        id.startsWith("textures/kit-fx/"),
    )
    .sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
    .map((id) => {
      const { url, bytes } = assetVariant(id);
      return { id, url, bytes };
    });
}

export async function loadKitAssets(
  signal: AbortSignal,
  install: (id: string, filename: string, bytes: Uint8Array) => void,
  staged?: Cache,
): Promise<void> {
  const files = kitFiles();
  if (!files.length) return;
  if (!files.some(({ id }) => id === "catalog/kit")) {
    throw new Error("Prepared kit is missing its catalog");
  }
  await installBatches(
    files,
    ({ url, bytes }) =>
      downloads.load(url, signal, false, () => {}, { staged, expectedBytes: bytes }),
    ({ id, url }, bytes) => {
      signal.throwIfAborted();
      install(id, new URL(url).pathname.split("/").at(-1)!, bytes);
    },
  );
}
