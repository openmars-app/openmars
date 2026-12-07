import { createHash } from "node:crypto";
import { NodeIO } from "@gltf-transform/core";
import { ALL_EXTENSIONS } from "@gltf-transform/extensions";
import { dedup, join, textureCompress } from "@gltf-transform/functions";
import sharp from "sharp";
import path from "node:path";
import { prepareMaterialTexture } from "./environment.ts";
import { bakeTextureStrength } from "./normal-strength.ts";

/** Content-addressed resources shared by every prepared instance of a model. */
export interface ModelResource {
  id: string;
  extension: ".png" | ".ktx2" | ".json";
  bytes: Buffer;
}
export interface SharedModel {
  bytes: Buffer;
  resources: ModelResource[];
}
type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");
const padded = (bytes: Buffer, fill = 0) => {
  const result = Buffer.alloc(Math.ceil(bytes.length / 4) * 4, fill);
  bytes.copy(result);
  return result;
};

/**
 * Keep the authored graph, clips and vertex data, but move material definitions
 * and their images out of the GLB. Material extras reference immutable shared
 * descriptors; the catalog renderer binds those descriptors before publication.
 */
export async function prepareSharedModel(
  input: Buffer,
  maxTextureSize: number,
): Promise<SharedModel> {
  if (!Number.isInteger(maxTextureSize) || maxTextureSize < 1 || maxTextureSize > 4096) {
    throw new Error("Invalid shared model texture size");
  }
  const io = new NodeIO().registerExtensions(ALL_EXTENSIONS);
  const document = await io.readBinary(new Uint8Array(input));
  await document.transform(
    dedup(),
    textureCompress({
      encoder: sharp,
      targetFormat: "png",
      resize: [maxTextureSize, maxTextureSize],
    }),
  );
  // Merge rigid siblings by shared material. Keep named nodes, sockets and
  // animated branches intact; contact meshes retain their separate mask.
  await document.transform(
    join({
      cleanup: false,
      filter: (node) =>
        !node.getSkin() &&
        !node
          .getMesh()
          ?.listPrimitives()
          .some((primitive) => primitive.getAttribute("COLOR_0")),
    }),
  );
  const encoded = Buffer.from(await io.writeBinary(document));
  const jsonLength = encoded.readUInt32LE(12);
  const json = JSON.parse(encoded.subarray(20, 20 + jsonLength).toString());
  const bin = encoded.subarray(28 + jsonLength);
  const resources = new Map<string, ModelResource>();
  const images: string[] = (json.images ?? []).map(
    (image: { bufferView?: number; mimeType?: string }) => {
      if (image.bufferView === undefined || image.mimeType !== "image/png") {
        throw new Error("Shared model images must be embedded PNGs after preparation");
      }
      const view = json.bufferViews[image.bufferView];
      const bytes = Buffer.from(
        bin.subarray(view.byteOffset ?? 0, (view.byteOffset ?? 0) + view.byteLength),
      );
      const id = `textures/kit/${digest(bytes)}`;
      resources.set(id, { id, extension: ".png", bytes });
      return id;
    },
  );
  const textures = (json.textures ?? []).map((texture: { source?: number; sampler?: number }) => {
    if (texture.source === undefined || !images[texture.source]) {
      throw new Error("Shared model texture is missing its image");
    }
    return {
      image: images[texture.source],
      sampler: texture.sampler === undefined ? {} : json.samplers[texture.sampler],
    };
  });
  // The stock renderer has no normal-scale or AO-strength uniform. Bake only
  // nondefault strengths into content-addressed variants, retaining shared maps.
  for (const material of json.materials ?? []) {
    for (const [slot, kind, field] of [
      ["normalTexture", "normal", "scale"],
      ["occlusionTexture", "occlusion", "strength"],
    ] as const) {
      const binding = material[slot];
      const strength = binding?.[field] ?? 1;
      if (strength === 1) continue;
      if (!Number.isFinite(strength) || strength < 0 || (kind === "occlusion" && strength > 1))
        throw new Error("Invalid texture strength");
      const source = textures[binding.index];
      const resource = resources.get(source.image)!;
      const bytes = await bakeTextureStrength(resource.bytes, kind, strength);
      const id = `textures/kit/${digest(bytes)}`;
      resources.set(id, { id, extension: ".png", bytes });
      binding.index = textures.length;
      textures.push({ ...source, image: id });
      binding[field] = 1;
    }
  }
  // Resolve every glTF textureInfo, including extension texture slots. All other
  // extension data remains in the descriptor, so no PBR property is discarded.
  async function resolve(value: Json, key = ""): Promise<Json> {
    if (Array.isArray(value)) return Promise.all(value.map((entry) => resolve(entry)));
    if (value && typeof value === "object") {
      const result: { [key: string]: Json } = {};
      for (const [name, entry] of Object.entries(value)) {
        if (name === "index" && /texture$/i.test(key)) {
          const texture = textures[entry as number];
          if (!texture) throw new Error("Invalid shared material texture reference");
          const source = resources.get(texture.image)!;
          const bytes = await prepareMaterialTexture(
            path.resolve(import.meta.dirname, "../../.."),
            source.bytes,
            /^(baseColorTexture|emissiveTexture)$/i.test(key),
          );
          const id = `textures/kit/${digest(bytes)}`;
          resources.set(id, { id, extension: ".ktx2", bytes });
          result.texture = { ...texture, image: id };
        } else {
          result[name] = await resolve(entry, name);
        }
      }
      return result;
    }
    return value;
  }
  json.materials = await Promise.all(
    (json.materials ?? []).map(async (material: { name?: string; extras?: object }) => {
      // Names are semantic hooks and belong to the model; material identity is
      // content-based so identically authored surfaces share across GLBs.
      const { name, extras, ...properties } = material;
      validatePreparedMaterial(properties);
      const bytes = Buffer.from(
        JSON.stringify({ version: 1, material: await resolve(properties as Json) }),
      );
      const id = `materials/kit/${digest(bytes)}`;
      resources.set(id, { id, extension: ".json", bytes });
      return { name, extras: { ...extras, openmarsMaterial: id } };
    }),
  );
  const imageViews = new Set<number>(
    (json.images ?? []).map((image: { bufferView: number }) => image.bufferView),
  );
  const remap = new Map<number, number>();
  const buffers: Buffer[] = [];
  let offset = 0;
  json.bufferViews = (json.bufferViews ?? []).flatMap(
    (view: { byteOffset?: number; byteLength: number; buffer: number }, index: number) => {
      if (imageViews.has(index)) return [];
      remap.set(index, remap.size);
      const bytes = padded(
        bin.subarray(view.byteOffset ?? 0, (view.byteOffset ?? 0) + view.byteLength),
      );
      const next = { ...view, buffer: 0, byteOffset: offset };
      offset += bytes.length;
      buffers.push(bytes);
      return [next];
    },
  );
  // Accessors (including sparse accessors) and extensions may reference views.
  function remapViews(value: unknown): void {
    if (!value || typeof value !== "object") return;
    for (const [key, entry] of Object.entries(value)) {
      if (key === "bufferView" && typeof entry === "number") {
        const index = remap.get(entry);
        if (index === undefined) throw new Error("Geometry shares a removed image buffer view");
        (value as Record<string, unknown>)[key] = index;
      } else remapViews(entry);
    }
  }
  delete json.images;
  delete json.textures;
  delete json.samplers;
  remapViews(json);
  const binary = Buffer.concat(buffers);
  json.buffers = [{ byteLength: binary.length }];
  const header = Buffer.alloc(20);
  const text = padded(Buffer.from(JSON.stringify(json)), 0x20);
  header.writeUInt32LE(0x46546c67, 0);
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(28 + text.length + binary.length, 8);
  header.writeUInt32LE(text.length, 12);
  header.writeUInt32LE(0x4e4f534a, 16);
  const binaryHeader = Buffer.alloc(8);
  binaryHeader.writeUInt32LE(binary.length, 0);
  binaryHeader.writeUInt32LE(0x004e4942, 4);
  return {
    bytes: Buffer.concat([header, text, binaryHeader, binary]),
    resources: [...resources.values()]
      .filter((resource) => resource.extension !== ".png")
      .sort((a, b) => a.id.localeCompare(b.id)),
  };
}

/** Reject unsupported authoring features before promoting a kit. */
export function validatePreparedMaterial(material: any): void {
  const supported = new Set([
    "KHR_materials_emissive_strength",
    "KHR_materials_ior",
    "KHR_materials_transmission",
    "KHR_materials_volume",
    "KHR_materials_unlit",
  ]);
  for (const [name, value] of Object.entries(material.extensions ?? {})) {
    if (!supported.has(name)) throw new Error(`Unsupported material extension ${name}`);
    if (Object.keys(value as object).some((key) => key.endsWith("Texture")))
      throw new Error(`Unsupported texture slot in ${name}`);
  }
  let transform: string | undefined;
  for (const binding of [
    material.pbrMetallicRoughness?.baseColorTexture,
    material.pbrMetallicRoughness?.metallicRoughnessTexture,
    material.normalTexture,
    material.occlusionTexture,
    material.emissiveTexture,
  ].filter(Boolean)) {
    if (Object.keys(binding.extensions ?? {}).some((name) => name !== "KHR_texture_transform"))
      throw new Error("Unsupported texture binding extension");
    const t = binding.extensions?.KHR_texture_transform ?? {};
    const scale = t.scale ?? [1, 1],
      offset = t.offset ?? [0, 0],
      rotation = t.rotation ?? 0;
    const channel = t.texCoord ?? binding.texCoord ?? 0;
    if (
      ![0, 1].includes(channel) ||
      scale.length !== 2 ||
      offset.length !== 2 ||
      ![...scale, ...offset, rotation].every(Number.isFinite)
    )
      throw new Error("Invalid material UV transform");
    const current = JSON.stringify([...scale, rotation, ...offset]);
    if (transform !== undefined && transform !== current)
      throw new Error("Material requires different transforms per texture slot");
    transform = current;
  }
}
