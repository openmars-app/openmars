/** Structural and physical checks before promoting an authored kit. */
export function validateKitCatalog(value: any): asserts value is {
  version: 1;
  units: "engine";
  metresPerUnit: number;
  assets: Record<string, any>;
  atlases?: Record<string, any>;
} {
  const fail = (message: string): never => {
    throw new Error(`Invalid kit catalog: ${message}`);
  };
  const finite = (n: any) => typeof n === "number" && Number.isFinite(n);
  const positive = (n: any) => finite(n) && n > 0;
  const polygon = (points: any): boolean => {
    if (
      !Array.isArray(points) ||
      points.length < 3 ||
      points.length > 256 ||
      points.some((p) => !Array.isArray(p) || p.length !== 2 || !p.every(finite))
    )
      return false;
    let sign = 0;
    for (let i = 0; i < points.length; i++) {
      const a = points[i],
        b = points[(i + 1) % points.length];
      if (Math.hypot(b[0] - a[0], b[1] - a[1]) < 1e-10) return false;
      for (const p of points) {
        const cross = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if (Math.abs(cross) > 1e-12) {
          if (sign && Math.sign(cross) !== sign) return false;
          sign = Math.sign(cross);
        }
      }
    }
    return sign !== 0;
  };
  if (
    value?.version !== 1 ||
    value.units !== "engine" ||
    !finite(value.metresPerUnit) ||
    Math.abs(value.metresPerUnit - 318.18) > 1e-6 ||
    !value.assets ||
    Array.isArray(value.assets)
  )
    fail("header");
  const entries = Object.entries(value.assets) as [string, any][];
  if (!entries.length || entries.length > 4096) fail("asset count");
  const atlases = value.atlases ?? {};
  if (Object.keys(atlases).length > 64) fail("atlas count");
  const atlasFiles = new Set<string>();
  for (const [id, a] of Object.entries(atlases) as [string, any][]) {
    if (
      !/^[a-z0-9_-]+$/.test(id) ||
      atlasFiles.has(a.file) ||
      !/^fx\/[a-z0-9_-]+\.png$/.test(a.file) ||
      ![a.columns, a.rows, a.frames].every(Number.isInteger) ||
      a.columns < 1 ||
      a.columns > 16 ||
      a.rows < 1 ||
      a.rows > 16 ||
      a.frames < 1 ||
      a.frames > 256 ||
      a.frames > a.columns * a.rows
    )
      fail("atlas");
    atlasFiles.add(a.file);
  }
  const files = new Set<string>(),
    identities = new Set<string>();
  for (const [id, asset] of entries) {
    if (!/^[a-z0-9_]+$/.test(id)) fail(`identity ${id}`);
    if (
      ![
        "building",
        "part",
        "prop",
        "landmark",
        "site",
        "dome",
        "wall",
        "fence",
        "vegetation",
        "rock",
        "ship",
        "port",
        "bird",
        "asteroid",
      ].includes(asset.category)
    )
      fail(`${id} category`);
    if (
      !positive(asset.height) ||
      !finite(asset.depth) ||
      asset.depth < 0 ||
      !Number.isInteger(asset.triangles) ||
      asset.triangles <= 0
    )
      fail(`${id} dimensions`);
    if (!polygon(asset.footprint?.polygon) || !positive(asset.footprint.radius))
      fail(`${id} footprint`);
    if (asset.footprint.swept && !polygon(asset.footprint.swept)) fail(`${id} animation sweep`);
    if (
      [...asset.footprint.polygon, ...(asset.footprint.swept ?? [])].some(
        (p) => Math.hypot(...(p as [number, number])) > asset.footprint.radius + 1e-6,
      )
    )
      fail(`${id} radius`);
    if (
      !Array.isArray(asset.tags) ||
      asset.tags.length > 64 ||
      new Set(asset.tags).size !== asset.tags.length ||
      asset.tags.some((t: any) => typeof t !== "string" || !t.length || t.length > 64)
    )
      fail(`${id} tags`);
    if (
      !asset.materials ||
      Object.keys(asset.materials).length !== asset.materialCount ||
      asset.materialCount <= 0
    )
      fail(`${id} materials`);
    if (
      asset.grid &&
      (!positive(asset.grid.bay) ||
        !positive(asset.grid.floor) ||
        ![asset.grid.baysX, asset.grid.baysZ, asset.grid.floors].every(
          (n) => Number.isInteger(n) && n > 0,
        ))
    )
      fail(`${id} grid`);
    if (
      asset.interior &&
      (!Array.isArray(asset.interior) ||
        asset.interior.length < 2 ||
        asset.interior[0].height !== 0 ||
        asset.interior.some(
          (p: any, i: number) =>
            !finite(p.height) ||
            !finite(p.radius) ||
            p.height < 0 ||
            p.height > asset.height ||
            p.radius < 0 ||
            p.radius > asset.footprint.radius ||
            (i > 0 &&
              (p.height <= asset.interior[i - 1].height ||
                p.radius > asset.interior[i - 1].radius)),
        ))
    )
      fail(`${id} enclosure interior`);
    const names = new Set<string>();
    if (!Array.isArray(asset.sockets) || asset.sockets.length > 256) fail(`${id} sockets`);
    for (const s of asset.sockets) {
      if (
        typeof s.name !== "string" ||
        !s.name ||
        names.has(s.name) ||
        ![
          "entry",
          "stack_top",
          "stack_bottom",
          "bridge",
          "snap",
          "ship_stand",
          "emitter_smoke",
          "emitter_vapor",
          "emitter",
        ].includes(s.kind) ||
        ![s.position, s.forward].every(
          (v) => Array.isArray(v) && v.length === 3 && v.every(finite),
        ) ||
        Math.abs(Math.hypot(...(s.forward as [number, number, number])) - 1) > 1e-6
      )
        fail(`${id} socket`);
      names.add(s.name);
    }
    if (
      asset.cutout &&
      (!polygon(asset.cutout.polygon) ||
        !positive(asset.cutout.depth) ||
        asset.cutout.depth > asset.depth + 1e-6)
    )
      fail(`${id} cutout`);
    if (
      asset.weather !== undefined &&
      (!asset.weather ||
        typeof asset.weather !== "object" ||
        Array.isArray(asset.weather) ||
        Object.keys(asset.weather).some((k) => !["sheltered", "heated", "heatRegions"].includes(k)))
    )
      fail(`${id} weather`);
    if (asset.weather?.heatRegions !== undefined) {
      const regions = asset.weather.heatRegions;
      if (
        !Array.isArray(regions) ||
        regions.length > 16 ||
        regions.some(
          (region: any) =>
            !region ||
            Object.keys(region).some((key) => !["polygon", "falloff"].includes(key)) ||
            !polygon(region.polygon) ||
            !positive(region.falloff) ||
            region.falloff > asset.footprint.radius * 2 ||
            region.polygon.some(
              (p: number[]) => Math.hypot(p[0], p[1]) > asset.footprint.radius + 1e-6,
            ),
        )
      ) {
        fail(`${id} weather heat region`);
      }
    }
    for (const names of [
      asset.contact,
      asset.terrainMatch,
      asset.weather?.sheltered,
      asset.weather?.heated,
    ]) {
      if (
        names &&
        (!Array.isArray(names) ||
          names.length > 16 ||
          new Set(names).size !== names.length ||
          names.some((n: any) => typeof n !== "string" || !n || n.length > 128))
      )
        fail(`${id} terrain contact`);
    }
    const purposes = new Set();
    for (const clip of asset.clips ?? []) {
      if (
        !["idle", "placement", "flight"].includes(clip.purpose) ||
        purposes.has(clip.purpose) ||
        clip.loop !== (clip.purpose === "idle")
      )
        fail(`${id} clip purpose`);
      purposes.add(clip.purpose);
    }
    if (asset.cutout?.opening) {
      const opening = asset.cutout.opening;
      const clip = asset.clips.find(
        (c: any) => c.name === opening.clip && c.purpose === "placement",
      );
      const keys = opening.keys;
      if (
        !clip ||
        !Array.isArray(keys) ||
        keys.length < 2 ||
        keys.length > 32 ||
        keys[0][0] !== 0 ||
        keys[0][1] !== 0 ||
        keys.at(-1)[0] !== clip.duration ||
        keys.at(-1)[1] !== 1 ||
        keys.some(
          (k: any, i: number) =>
            !Array.isArray(k) ||
            k.length !== 2 ||
            !k.every(finite) ||
            k[0] < 0 ||
            k[0] > clip.duration ||
            k[1] < 0 ||
            k[1] > 1 ||
            (i > 0 && (k[0] <= keys[i - 1][0] || k[1] < keys[i - 1][1])),
        )
      )
        fail(`${id} opening`);
    }
    if (asset.effects && (!Array.isArray(asset.effects) || asset.effects.length > 16))
      fail(`${id} effects`);
    const effectNames = new Set<string>();
    for (const effect of asset.effects ?? []) {
      if (!atlases[effect.atlas] || !asset.sockets.some((s: any) => s.name === effect.socket))
        fail(`${id} effect references`);
      const range = (r: any) =>
        Array.isArray(r) && r.length === 2 && r.every(finite) && r[0] <= r[1];
      if (
        effectNames.has(effect.name) ||
        typeof effect.name !== "string" ||
        !effect.name ||
        !["alpha", "additive"].includes(effect.blend) ||
        !["random-start", "over-life", "loop"].includes(effect.frameMode) ||
        !positive(effect.frameRate) ||
        effect.frameRate > 60 ||
        !finite(effect.rate) ||
        effect.rate < 0 ||
        effect.rate > 64 ||
        !Number.isInteger(effect.burst) ||
        effect.burst < 0 ||
        effect.burst > 128 ||
        !range(effect.lifetime) ||
        effect.lifetime[0] < 0.05 ||
        effect.lifetime[1] > 10 ||
        !range(effect.speed) ||
        effect.speed[0] < 0 ||
        !range(effect.rotation) ||
        !Array.isArray(effect.size) ||
        effect.size.length !== 2 ||
        effect.size.some((n: any) => !finite(n) || n < 0) ||
        ![effect.spread, effect.gravity, effect.drag, effect.emissive, effect.wind].every(finite) ||
        !finite(effect.spawnRadius ?? 0) ||
        (effect.spawnRadius ?? 0) < 0 ||
        (effect.spawnRadius ?? 0) > 1 ||
        effect.spread < 0 ||
        effect.spread > Math.PI ||
        effect.drag < 0 ||
        effect.emissive < 0 ||
        effect.wind < 0 ||
        effect.wind > 1 ||
        !Array.isArray(effect.colour) ||
        effect.colour.length !== 2 ||
        effect.colour.some(
          (c: any) =>
            !Array.isArray(c) || c.length !== 4 || c.some((n: any) => !finite(n) || n < 0),
        ) ||
        effect.colour.some((c: any) => c[3] > 1)
      )
        fail(`${id} effect parameters`);
      effectNames.add(effect.name);
      const when = effect.when;
      if (
        !when ||
        (when.always !== true &&
          !asset.clips.some(
            (c: any) =>
              c.purpose === "placement" &&
              c.name === when.clip &&
              finite(when.from) &&
              finite(when.to) &&
              when.from >= 0 &&
              when.to > when.from &&
              when.to <= c.duration,
          ))
      )
        fail(`${id} effect activation`);
    }
    if (
      !Array.isArray(asset.clips) ||
      asset.clips.length > 3 ||
      asset.clips.some(
        (c: any) =>
          !c.name ||
          !positive(c.duration) ||
          typeof c.loop !== "boolean" ||
          !Array.isArray(c.nodes) ||
          !c.nodes.length,
      )
    )
      fail(`${id} clips`);
    if (
      !Array.isArray(asset.lods) ||
      !asset.lods.length ||
      asset.lods.length > 8 ||
      asset.lods[0].file !== asset.file ||
      asset.lods[0].triangles !== asset.triangles
    )
      fail(`${id} LODs`);
    let previous = Infinity;
    for (const lod of asset.lods) {
      if (
        !/^[a-z0-9_.-]+\.glb$/.test(lod.file) ||
        lod.file.includes("..") ||
        files.has(lod.file) ||
        !Number.isInteger(lod.triangles) ||
        lod.triangles <= 0 ||
        lod.triangles > previous
      )
        fail(`${id} LOD file`);
      const identity = lod.file.slice(0, -4).replaceAll("_", "-");
      if (identities.has(identity)) fail(`${id} colliding model identity`);
      files.add(lod.file);
      identities.add(identity);
      previous = lod.triangles;
    }
  }
}
