import { expect, test } from "bun:test";
import { promises as fs } from "node:fs";
import os from "node:os";
import path from "node:path";
import { Document, NodeIO } from "@gltf-transform/core";
import { importKit } from "./import-kit";
import { validateKitCatalog } from "./kit-catalog";
test("requires complete approved exports before updating source catalog", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "kit-import-"));
  try {
    const source = path.join(root, "export");
    await fs.mkdir(source);
    await fs.mkdir(path.join(root, "assets"));
    await fs.writeFile(
      path.join(root, "assets/catalog.json"),
      JSON.stringify({
        version: 1,
        assets: [{ id: "models/planet", source: "planet.glb", profile: "model" }],
      }),
    );
    await fs.writeFile(path.join(root, "assets/profiles.json"), "{}");
    const manifest = {
      version: 1,
      units: "engine",
      metresPerUnit: 318.18,
      assets: {
        office_tower: {
          file: "office_tower.glb",
          category: "building",
          tags: ["office"],
          height: 1,
          depth: 0,
          triangles: 1,
          materialCount: 1,
          materials: { surface: "structure" },
          sockets: [],
          clips: [],
          footprint: {
            polygon: [
              [-1, -1],
              [1, -1],
              [1, 1],
              [-1, 1],
            ],
            radius: 2,
          },
          lods: [{ file: "office_tower.glb", triangles: 1 }],
        },
      },
    };
    await fs.writeFile(path.join(source, "catalog.json"), JSON.stringify(manifest));
    await expect(importKit(source, root)).rejects.toThrow();
    expect(
      JSON.parse(await fs.readFile(path.join(root, "assets/catalog.json"), "utf8")).assets,
    ).toHaveLength(1);
    const document = new Document();
    const buffer = document.createBuffer();
    const positions = document
      .createAccessor()
      .setType("VEC3")
      .setArray(new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]))
      .setBuffer(buffer);
    document
      .createScene()
      .addChild(
        document
          .createNode("surface_node")
          .setMesh(
            document
              .createMesh()
              .addPrimitive(
                document
                  .createPrimitive()
                  .setAttribute("POSITION", positions)
                  .setMaterial(document.createMaterial("surface")),
              ),
          ),
      );
    await fs.writeFile(
      path.join(source, "office_tower.glb"),
      await new NodeIO().writeBinary(document),
    );
    const weatherCatalog = (name: string) => ({
      ...manifest,
      assets: {
        office_tower: {
          ...manifest.assets.office_tower,
          weather: {
            sheltered: [name],
            heated: [],
            heatRegions: [
              {
                polygon: [
                  [-0.1, -0.1],
                  [0.1, -0.1],
                  [0.1, 0.1],
                  [-0.1, 0.1],
                ],
                falloff: 0.1,
              },
            ],
          },
        },
      },
    });
    for (const falloff of [0, -1, NaN, 4.01]) {
      const rejected = weatherCatalog("surface_node");
      rejected.assets.office_tower.weather.heatRegions[0].falloff = falloff;
      expect(() => validateKitCatalog(rejected)).toThrow();
    }
    const outside = weatherCatalog("surface_node");
    outside.assets.office_tower.weather.heatRegions[0].polygon[0] = [-2, -2];
    expect(() => validateKitCatalog(outside)).toThrow();
    const excessive = weatherCatalog("surface_node");
    excessive.assets.office_tower.weather.heatRegions = Array.from({ length: 17 }, () => ({
      polygon: [
        [-0.1, -0.1],
        [0.1, -0.1],
        [0.1, 0.1],
        [-0.1, 0.1],
      ],
      falloff: 0.1,
    }));
    expect(() => validateKitCatalog(excessive)).toThrow();
    await fs.writeFile(
      path.join(source, "catalog.json"),
      JSON.stringify(weatherCatalog("missing_interior")),
    );
    await expect(importKit(source, root)).rejects.toThrow("Kit preflight failed");
    await fs.writeFile(
      path.join(source, "catalog.json"),
      JSON.stringify(weatherCatalog("surface_node")),
    );
    await importKit(source, root);
    const installed = JSON.parse(
      await fs.readFile(path.join(root, "assets/original/catalog/kit.json"), "utf8"),
    );
    expect(installed.assets.office_tower.weather.sheltered).toEqual(["surface_node"]);
    expect(installed.assets.office_tower.weather.heatRegions).toEqual(
      weatherCatalog("surface_node").assets.office_tower.weather.heatRegions,
    );
    const catalog = JSON.parse(await fs.readFile(path.join(root, "assets/catalog.json"), "utf8"));
    expect(catalog.assets.map((e: { id: string }) => e.id)).toEqual([
      "models/planet",
      "models/kit/office-tower",
      "catalog/kit",
    ]);
    expect(
      JSON.parse(await fs.readFile(path.join(root, "assets/profiles.json"), "utf8"))["kit-model"]
        .gltf.sharedMaterials,
    ).toBe(true);
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});
