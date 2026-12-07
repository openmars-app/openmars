/** Promote approved author exports into the existing source catalog. */
import { promises as fs } from "node:fs";
import path from "node:path";
import sharp from "sharp";
import { validateKitModel } from "./validate-kit-model.ts";
import { validateKitCatalog } from "./kit-catalog.ts";
import { prepareSharedModel } from "./shared-model.ts";
import { safePath, repoRoot } from "./pipeline.ts";

export async function importKit(source: string, root = repoRoot): Promise<void> {
  const manifest = JSON.parse(await fs.readFile(path.join(source, "catalog.json"), "utf8"));
  validateKitCatalog(manifest);
  const entries = Object.entries(manifest.assets) as Array<
    [string, { file: string; lods: Array<{ file: string }> }]
  >;
  if (!entries.length) throw new Error("Empty authored kit");
  const files = new Set<string>();
  for (const [id, asset] of entries) {
    if (
      !/^[a-z0-9_]+$/.test(id) ||
      !Array.isArray(asset.lods) ||
      asset.lods[0]?.file !== asset.file
    )
      throw new Error(`Invalid authored kit asset ${id}`);
    for (const lod of asset.lods) {
      if (!/^[a-z0-9_.-]+\.glb$/.test(lod.file) || lod.file.includes(".."))
        throw new Error(`Invalid kit filename ${lod.file}`);
      files.add(lod.file);
    }
  }
  const authoredFiles = (await fs.readdir(source)).filter((file) => file.endsWith(".glb"));
  const missing = authoredFiles.filter((file) => !files.has(file));
  if (missing.length) throw new Error(`Uncatalogued authored models: ${missing.join(", ")}`);
  // Validate and prepare one file at a time: the complete source library can
  // exceed browser memory even though its deduplicated runtime kit is small.
  const sources = [...files].sort();
  for (const asset of Object.values(manifest.assets)) {
    for (let i = 0; i < asset.lods.length; i++) {
      const file = asset.lods[i].file;
      try {
        const bytes = await fs.readFile(safePath(source, file));
        await validateKitModel(bytes, asset, asset.lods[i].triangles, i === 0);
        await prepareSharedModel(bytes, 1024);
      } catch (error) {
        throw new Error(`Kit preflight failed for ${file}`, { cause: error });
      }
    }
  }
  const atlasFiles: string[] = [];
  for (const atlas of Object.values(manifest.atlases ?? {}) as Array<{ file: string }>) {
    const metadata = await sharp(await fs.readFile(safePath(source, atlas.file))).metadata();
    if (
      metadata.format !== "png" ||
      !metadata.width ||
      !metadata.height ||
      metadata.width > 1024 ||
      metadata.height > 1024 ||
      metadata.width & (metadata.width - 1) ||
      metadata.height & (metadata.height - 1)
    )
      throw new Error(`Invalid effect atlas ${atlas.file}`);
    atlasFiles.push(atlas.file);
  }
  const catalogPath = path.join(root, "assets/catalog.json");
  const catalog = JSON.parse(await fs.readFile(catalogPath, "utf8"));
  catalog.assets = catalog.assets.filter(
    (e: { id: string }) =>
      e.id !== "catalog/kit" &&
      !e.id.startsWith("models/kit/") &&
      !e.id.startsWith("textures/kit-fx/"),
  );
  const destination = path.join(root, "assets/original/models/kit");
  await fs.mkdir(destination, { recursive: true });
  for (const old of await fs.readdir(destination)) {
    if (old.endsWith(".glb") && !files.has(old)) await fs.unlink(path.join(destination, old));
  }
  for (const file of sources) {
    await fs.copyFile(safePath(source, file), path.join(destination, file));
    catalog.assets.push({
      id: `models/kit/${file.slice(0, -4).replaceAll("_", "-")}`,
      source: `models/kit/${file}`,
      profile: "kit-model",
    });
  }
  await fs.mkdir(path.join(root, "assets/original/textures/kit-fx"), { recursive: true });
  for (const old of await fs.readdir(path.join(root, "assets/original/textures/kit-fx"))) {
    if (old.endsWith(".png") && !atlasFiles.some((file) => path.basename(file) === old))
      await fs.unlink(path.join(root, "assets/original/textures/kit-fx", old));
  }
  for (const file of atlasFiles) {
    const name = path.basename(file);
    await fs.copyFile(
      safePath(source, file),
      path.join(root, "assets/original/textures/kit-fx", name),
    );
    catalog.assets.push({
      id: `textures/kit-fx/${name.slice(0, -4).replaceAll("_", "-")}`,
      source: `textures/kit-fx/${name}`,
      profile: "copy",
    });
  }
  await fs.mkdir(path.join(root, "assets/original/catalog"), { recursive: true });
  await fs.writeFile(
    path.join(root, "assets/original/catalog/kit.json"),
    JSON.stringify(manifest, null, 2) + "\n",
  );
  catalog.assets.push({ id: "catalog/kit", source: "catalog/kit.json", profile: "copy" });
  const profilesPath = path.join(root, "assets/profiles.json");
  const profiles = JSON.parse(await fs.readFile(profilesPath, "utf8"));
  profiles["kit-model"] = { gltf: { maxTextureSize: 1024, sharedMaterials: true } };
  await fs.writeFile(profilesPath, JSON.stringify(profiles, null, 2) + "\n");
  await fs.writeFile(catalogPath, JSON.stringify(catalog, null, 2) + "\n");
}
if (import.meta.main) {
  const source = process.argv[2];
  if (!source)
    throw new Error("Usage: bun scripts/assets/import-kit.ts PATH_TO_APPROVED_GLB_DIRECTORY");
  await importKit(path.resolve(source));
}
