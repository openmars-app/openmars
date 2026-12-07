import { NodeIO } from "@gltf-transform/core";
import { ALL_EXTENSIONS } from "@gltf-transform/extensions";
/** Cross-check author metadata against the graph that the renderer will consume. */
export async function validateKitModel(
  bytes: Buffer,
  asset: any,
  triangles: number,
  primary: boolean,
): Promise<void> {
  const document = await new NodeIO().registerExtensions(ALL_EXTENSIONS).readBinary(bytes);
  const root = document.getRoot();
  const scene = root.listScenes()[0];
  if (!scene) throw new Error(`Model ${asset.file} has no scene`);
  let actualTriangles = 0;
  const materialNames = new Set<string>();
  for (const node of root.listNodes()) {
    if (node.getScale().some((v) => Math.abs(v - 1) > 1e-6))
      throw new Error(`${asset.file}: unbaked node scale`);
    const matrix = node.getWorldMatrix();
    for (const primitive of node.getMesh()?.listPrimitives() ?? []) {
      if (primitive.getMode() !== 4) throw new Error(`${asset.file}: only triangles are supported`);
      const positions = primitive.getAttribute("POSITION");
      if (!positions) throw new Error(`${asset.file}: missing positions`);
      actualTriangles += (primitive.getIndices()?.getCount() ?? positions.getCount()) / 3;
      const material = primitive.getMaterial();
      if (!material || !asset.materials[material.getName()])
        throw new Error(`${asset.file}: undeclared material`);
      materialNames.add(material.getName());
      const point = [0, 0, 0];
      for (let i = 0; i < positions.getCount(); i++) {
        positions.getElement(i, point);
        const x = matrix[0] * point[0] + matrix[4] * point[1] + matrix[8] * point[2] + matrix[12];
        const y = matrix[1] * point[0] + matrix[5] * point[1] + matrix[9] * point[2] + matrix[13];
        const z = matrix[2] * point[0] + matrix[6] * point[1] + matrix[10] * point[2] + matrix[14];
        if (
          ![x, y, z].every(Number.isFinite) ||
          y > asset.height + 1e-5 ||
          y < -asset.depth - 1e-5 ||
          Math.hypot(x, z) > asset.footprint.radius + 1e-5
        )
          throw new Error(`${asset.file}: geometry exceeds metadata`);
      }
    }
  }
  if (actualTriangles !== triangles)
    throw new Error(`${asset.file}: triangle count mismatch ${actualTriangles}/${triangles}`);
  if (primary && materialNames.size !== asset.materialCount)
    throw new Error(`${asset.file}: material count mismatch`);
  const namedNodes = root.listNodes().filter((n) => n.getName());
  const nodes = new Map(namedNodes.map((n) => [n.getName(), n]));
  if (nodes.size !== namedNodes.length) throw new Error(`${asset.file}: duplicate named nodes`);
  for (const name of [...(asset.weather?.sheltered ?? []), ...(asset.weather?.heated ?? [])]) {
    if (!nodes.has(name)) throw new Error(`${asset.file}: missing weather node ${name}`);
  }
  for (const name of new Set<string>([...(asset.contact ?? []), ...(asset.terrainMatch ?? [])])) {
    const node = nodes.get(name);
    if (!node?.getMesh()) throw new Error(`${asset.file}: missing contact mesh ${name}`);
    for (const primitive of node.getMesh()!.listPrimitives()) {
      const colours = primitive.getAttribute("COLOR_0");
      if (!colours || colours.getType() !== "VEC4")
        throw new Error(`${asset.file}: contact needs RGBA vertex mask`);
      const rgba = [0, 0, 0, 0];
      for (let i = 0; i < colours.getCount(); i++) {
        colours.getElement(i, rgba);
        if (
          rgba.some((v) => !Number.isFinite(v)) ||
          rgba.slice(0, 3).some((v) => Math.abs(v - 1) > 1e-5) ||
          rgba[3] < 0 ||
          rgba[3] > 1
        )
          throw new Error(`${asset.file}: invalid contact mask`);
      }
      const material = primitive.getMaterial();
      if (material?.getAlphaMode() !== "OPAQUE")
        throw new Error(`${asset.file}: contact must be opaque`);
    }
  }
  const clipNames = new Set(asset.clips.map((c: any) => c.name));
  for (const animation of root.listAnimations()) {
    if (!clipNames.has(animation.getName()))
      throw new Error(`${asset.file}: undeclared animation ${animation.getName()}`);
  }
  for (const socket of asset.sockets) {
    const node = nodes.get(socket.name);
    if (!node) throw new Error(`${asset.file}: missing socket ${socket.name}`);
    const m = node.getWorldMatrix();
    if (socket.position.some((v: number, i: number) => Math.abs(v - m[12 + i]) > 1e-5))
      throw new Error(`${asset.file}: socket position mismatch`);
  }
  if (primary)
    for (const clip of asset.clips) {
      const animation = root.listAnimations().find((a) => a.getName() === clip.name);
      if (!animation) throw new Error(`${asset.file}: missing clip ${clip.name}`);
      const duration = Math.max(
        ...animation.listSamplers().map((s) => s.getInput()?.getMax([])[0] ?? 0),
      );
      if (Math.abs(duration - clip.duration) > 1e-3)
        throw new Error(`${asset.file}: clip duration mismatch`);
      const targets = new Set(
        animation.listChannels().map((channel) => channel.getTargetNode()?.getName()),
      );
      for (const name of clip.nodes) {
        if (!nodes.has(name) || !targets.has(name))
          throw new Error(`${asset.file}: missing animated target ${name}`);
      }
      if ([...targets].some((name) => !clip.nodes.includes(name)))
        throw new Error(`${asset.file}: undeclared animated target`);
    }
}
