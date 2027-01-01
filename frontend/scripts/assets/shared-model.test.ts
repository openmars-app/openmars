import { beforeAll, expect, test } from "bun:test";
import { Document, NodeIO } from "@gltf-transform/core";
import { KHRMaterialsEmissiveStrength } from "@gltf-transform/extensions";
import path from "node:path";
import sharp from "sharp";
import { prepareAssetTool } from "./environment.ts";
import { prepareSharedModel } from "./shared-model.ts";

// This suite can run first, before the pipeline tests have built the Rust tool.
beforeAll(async () => {
  await prepareAssetTool(path.resolve(import.meta.dirname, "../../.."));
}, 300_000);

async function fixture() {
  const doc = new Document();
  const buffer = doc.createBuffer();
  const accessor = (
    name: string,
    type: "SCALAR" | "VEC3" | "VEC4",
    array: Float32Array<ArrayBuffer>,
  ) => doc.createAccessor(name).setType(type).setArray(array).setBuffer(buffer);
  const positions = accessor("position", "VEC3", new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]));
  const image = await sharp({ create: { width: 8, height: 8, channels: 4, background: "#aabbcc" } })
    .png()
    .toBuffer();
  const texture = doc.createTexture("shared").setImage(image).setMimeType("image/png");
  const strength = doc
    .createExtension(KHRMaterialsEmissiveStrength)
    .createEmissiveStrength()
    .setEmissiveStrength(3);
  const material = doc
    .createMaterial("window")
    .setBaseColorFactor([0.1, 0.2, 0.3, 0.4])
    .setBaseColorTexture(texture)
    .setNormalTexture(texture)
    .setNormalScale(0.25)
    .setRoughnessFactor(0.6)
    .setMetallicFactor(0.7)
    .setAlphaMode("BLEND")
    .setDoubleSided(true)
    .setEmissiveFactor([1, 0.5, 0.2])
    .setExtension("KHR_materials_emissive_strength", strength);
  material.getBaseColorTextureInfo()!.setWrapS(33071).setTexCoord(1);
  const mesh = doc
    .createMesh("mesh")
    .addPrimitive(doc.createPrimitive().setAttribute("POSITION", positions).setMaterial(material));
  const root = doc.createNode("root").setMesh(mesh);
  const socket = doc.createNode("ship-stand").setTranslation([1, 2, 3]);
  const joint = doc.createNode("joint");
  root.addChild(socket).addChild(joint);
  root.setSkin(doc.createSkin("skeleton").addJoint(joint));
  doc.createScene().addChild(root);
  const times = accessor("time", "SCALAR", new Float32Array([0, 1]));
  const translations = accessor("motion", "VEC3", new Float32Array([0, 0, 0, 0, 2, 0]));
  const sampler = doc.createAnimationSampler().setInput(times).setOutput(translations);
  doc
    .createAnimation("operate")
    .addSampler(sampler)
    .addChannel(
      doc
        .createAnimationChannel()
        .setTargetNode(socket)
        .setTargetPath("translation")
        .setSampler(sampler),
    );
  const io = new NodeIO().registerExtensions([KHRMaterialsEmissiveStrength]);
  return { bytes: Buffer.from(await io.writeBinary(doc)), io };
}

test("extracts shared PBR data without flattening sockets, skeletons or animations", async () => {
  const { bytes, io } = await fixture();
  const result = await prepareSharedModel(bytes, 8);
  const root = (await io.readBinary(result.bytes)).getRoot();
  expect(root.listTextures()).toHaveLength(0);
  expect(root.listNodes().map((node) => node.getName())).toEqual(["root", "ship-stand", "joint"]);
  expect(root.listNodes()[1].getTranslation()).toEqual([1, 2, 3]);
  expect(root.listSkins()[0].listJoints()[0].getName()).toBe("joint");
  expect(root.listAnimations()[0].getName()).toBe("operate");
  expect(Array.from(root.listAnimations()[0].listSamplers()[0].getOutput()!.getArray()!)).toEqual([
    0, 0, 0, 0, 2, 0,
  ]);
  expect(
    Array.from(root.listMeshes()[0].listPrimitives()[0].getAttribute("POSITION")!.getArray()!),
  ).toEqual([0, 0, 0, 1, 0, 0, 0, 1, 0]);
  const id = root.listMaterials()[0].getExtras().openmarsMaterial;
  const descriptor = JSON.parse(
    result.resources.find((resource) => resource.id === id)!.bytes.toString(),
  ).material;
  expect(descriptor.alphaMode).toBe("BLEND");
  expect(descriptor.doubleSided).toBe(true);
  expect(descriptor.pbrMetallicRoughness.baseColorFactor).toEqual([0.1, 0.2, 0.3, 0.4]);
  expect(descriptor.pbrMetallicRoughness.roughnessFactor).toBe(0.6);
  expect(descriptor.pbrMetallicRoughness.metallicFactor).toBe(0.7);
  expect(descriptor.pbrMetallicRoughness.baseColorTexture.texCoord).toBe(1);
  expect(descriptor.pbrMetallicRoughness.baseColorTexture.texture.sampler.wrapS).toBe(33071);
  expect(descriptor.normalTexture.scale).toBe(1);
  expect(descriptor.extensions.KHR_materials_emissive_strength.emissiveStrength).toBe(3);
  expect(result.resources.filter((resource) => resource.extension === ".ktx2")).toHaveLength(2);
  expect(await prepareSharedModel(bytes, 8)).toEqual(result);
});

test("validates preparation limits", async () => {
  const { bytes } = await fixture();
  await Promise.all(
    [0, -1, 1.5, 8192, NaN].map((size) =>
      expect(prepareSharedModel(bytes, size)).rejects.toThrow("texture size"),
    ),
  );
});

test("rejects unsupported extension textures and per-slot UV transforms", async () => {
  const { validatePreparedMaterial } = await import("./shared-model.ts");
  expect(() =>
    validatePreparedMaterial({
      extensions: { KHR_materials_transmission: { transmissionTexture: { index: 0 } } },
    }),
  ).toThrow("Unsupported texture slot");
  expect(() =>
    validatePreparedMaterial({
      normalTexture: {},
      pbrMetallicRoughness: {
        baseColorTexture: { extensions: { KHR_texture_transform: { scale: [2, 2] } } },
      },
    }),
  ).toThrow("different transforms");
  expect(() =>
    validatePreparedMaterial({
      pbrMetallicRoughness: {
        baseColorTexture: { extensions: { KHR_texture_transform: { scale: [2, 2], texCoord: 1 } } },
      },
    }),
  ).not.toThrow();
});

test("batches rigid siblings but retains animated nodes and contact masks", async () => {
  const doc = new Document();
  const buffer = doc.createBuffer();
  const positions = doc
    .createAccessor()
    .setType("VEC3")
    .setArray(new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]))
    .setBuffer(buffer);
  const color = doc
    .createAccessor()
    .setType("VEC4")
    .setArray(new Float32Array([1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 0.5]))
    .setBuffer(buffer);
  const material = doc.createMaterial("metal");
  const parent = doc.createNode("root");
  doc.createScene().addChild(parent);
  for (const name of ["rigid_a", "rigid_b", "moving", "contact"]) {
    const primitive = doc
      .createPrimitive()
      .setAttribute("POSITION", positions)
      .setMaterial(material);
    if (name === "contact") primitive.setAttribute("COLOR_0", color);
    parent.addChild(doc.createNode(name).setMesh(doc.createMesh().addPrimitive(primitive)));
  }
  const moving = parent.listChildren()[2];
  const times = doc
    .createAccessor()
    .setType("SCALAR")
    .setArray(new Float32Array([0, 1]))
    .setBuffer(buffer);
  const sampler = doc
    .createAnimationSampler()
    .setInput(times)
    .setOutput(
      doc
        .createAccessor()
        .setType("VEC3")
        .setArray(new Float32Array([0, 0, 0, 0, 1, 0]))
        .setBuffer(buffer),
    );
  doc
    .createAnimation("idle")
    .addSampler(sampler)
    .addChannel(
      doc
        .createAnimationChannel()
        .setSampler(sampler)
        .setTargetNode(moving)
        .setTargetPath("translation"),
    );
  const io = new NodeIO();
  const output = await prepareSharedModel(Buffer.from(await io.writeBinary(doc)), 8);
  const prepared = (await io.readBinary(output.bytes)).getRoot();
  const nodes = prepared.listNodes();
  expect(
    nodes
      .find((n) => n.getName() === "moving")
      ?.getMesh()
      ?.listPrimitives(),
  ).toHaveLength(1);
  expect(
    nodes
      .find((n) => n.getName() === "contact")
      ?.getMesh()
      ?.listPrimitives()[0]
      .getAttribute("COLOR_0")
      ?.getCount(),
  ).toBe(3);
  expect(
    nodes
      .filter((n) => n.getName().startsWith("rigid_"))
      .flatMap((n) => n.getMesh()?.listPrimitives() ?? []),
  ).toHaveLength(1);
  expect(prepared.listAnimations()[0].listChannels()[0].getTargetNode()?.getName()).toBe("moving");
});
