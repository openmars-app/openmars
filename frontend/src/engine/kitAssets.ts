import { assets } from "../assets/generated/registry";
import { assetUrl, type AssetId } from "../assets";
import { AssetByteCache } from "./assetCache";

const downloads = new AssetByteCache(0);
export function kitAssetIds(): string[] {
  return Object.keys(assets)
    .filter(
      (id) =>
        id === "catalog/kit" ||
        /^(models|materials|textures)\/kit\//.test(id) ||
        id.startsWith("textures/kit-fx/"),
    )
    .sort((a, b) => {
      const rank = (id: string) =>
        id === "catalog/kit"
          ? 0
          : id.startsWith("textures/")
            ? 1
            : id.startsWith("materials/")
              ? 2
              : 3;
      return rank(a) - rank(b) || a.localeCompare(b);
    });
}
/** Load immutable prepared resources through the same hashed registry as UI media. */
export async function loadKitAssets(
  signal: AbortSignal,
  install: (id: string, filename: string, bytes: Uint8Array) => void,
): Promise<void> {
  const ids = kitAssetIds();
  if (ids.length === 0) return;
  if (!ids.includes("catalog/kit")) throw new Error("Prepared kit is missing its catalog");
  for (const id of ids) {
    const url = assetUrl(id as AssetId);
    // The whole kit is installed once per renderer. Its hashed downloads are
    // HTTP-cacheable, so each encoded JS buffer can be released after install.
    const bytes = await downloads.load(url, signal, false, () => {});
    signal.throwIfAborted();
    install(id, new URL(url).pathname.split("/").at(-1)!, bytes);
  }
}
