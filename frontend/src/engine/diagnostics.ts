import type { BodyId, FocusTarget, GraphicsSettings } from "./scene.generated";
/** Actual live blast dependencies, encoded compositor work and GPU lifetime. */
export interface BlastDiagnostics {
  ready: boolean;
  sites: number;
  target: { extent: [number, number]; bytes: number; format: string; encoded: boolean } | null;
  bytes: number;
  allocations: number;
  retirements: number;
  retired: number;
  encodedFrames: number;
  draws: number;
  uniformBytes: number;
  uniformAllocations: number;
  uniformRetirements: number;
  buffer: string;
  shake: [number, number] | null;
  sample: {
    coordinate: [number, number, number];
    seed: number;
    entity: string;
    warmFrames: number;
    age: number | null;
    missile: [number, number, number];
    missileVisible: boolean;
    waveTag: number;
  }[];
}

/** Renderer-local crater event timelines gated by queued GPU preparation. */
export interface NuclearTimelineDiagnostics {
  events: {
    coordinate: [number, number, number];
    start: number | null;
    motionStart: number | null;
  }[];
}

export interface CraterDiagnostics {
  ready: boolean;
  sites: number;
  pending: number;
  building: boolean;
  uniforms: number;
  meshBytes: number;
  geometryBuilds: number;
  uniformWrites: number;
  retiredUniforms: number;
  sample: {
    coordinate: [number, number, number];
    seed: number;
    entity: string;
    buffer: string;
    meshes: string[];
    warmFrames: number;
    coverage: number;
    entryScale: number;
    fragments: number;
    fragmentSample: { entity: string; settledPosition: number[]; seedColor: number[] }[];
  }[];
}

/** Bounded shared sprite ownership and actual native simulation samples. */
export interface ParticleDiagnostics {
  ready: boolean;
  sprites: number;
  pools: number;
  vents: number;
  pending: number;
  uniforms: number;
  spawns: number;
  retiredUniforms: number;
  paletteBuffer: string | null;
  imageMips: number | null;
  imageSize: [number, number] | null;
  sample: {
    coordinate: [number, number, number];
    kind: "Placement" | "Volcano" | "Mining" | "Mohole";
    seed: number;
    born: number;
    poolBorn: number;
    warmFrames: number;
    positions: number[][];
  }[];
  ventSample: {
    coordinate: [number, number, number];
    warmFrames: number;
    sprites: number;
    sample: { node: string; position: number[]; scale: number; tag: number }[];
  }[];
}

/** Authored celestial bodies and queued GPU warm-up readiness. */
export interface SpaceDiagnostics {
  ready: boolean;
  focus: FocusTarget;
  seconds: number;
  bodies: {
    body: BodyId;
    entity: string;
    position: [number, number, number];
    rotation: [number, number, number, number];
    point: [number, number] | null;
    parts: number;
    surface: string | null;
    warmFrames: number;
  }[];
  sun: { point: [number, number] | null; radius: number | null };
  sunParts: number;
  sunWarmFrames: number;
  orbitLines: number;
  orbitWarmFrames: number;
  warmCamera: boolean;
  phobos: { radius: number; contentRadius: number; vertices: number; triangles: number } | null;
}

export interface KitDiagnostics {
  batched: boolean;
  batchDraws: number;
  lodFading: number;
  retainedBatches: number;
  ready: boolean;
  tiles: number;
  instances: number;
  pending: number;
  sample: {
    coordinate: number[];
    seed: number;
    ready: boolean;
    retiring: boolean;
    unmet: string[];
    assets: string[];
    lods: number[];
  }[];
}

export interface FaunaDiagnostics {
  ready: boolean;
  birds: number;
  spawns: number;
  graphs: number;
  sample: { tile: number[]; index: number; root: string; position: number[] | null }[];
}

export interface OffworldDiagnostics {
  modules: number;
  ports: BodyId[];
  ready: boolean;
  ships: number;
  fleet: {
    owner: string;
    ordinal: number;
    status: "Parked" | "Unavailable" | "Flying" | "Landed" | "Departing";
    position: number[];
    rotation: number[];
    destination: BodyId | null;
  }[];
}

export interface LabelDiagnostics {
  ready: boolean;
  warmFrames: number;
  warmCamera: boolean;
  glyphs: number;
  atlasPages: number;
  fontMaskBytes: number;
  materials: number;
  entries: {
    id: string;
    root: string;
    ordinal: number;
    name: string | null;
    icons: number;
    credits: number[];
    parts: number;
    scale: number | null;
    opacity: number | null;
    fontParts: number;
  }[];
}

export interface SceneDiagnostics {
  graphics: GraphicsSettings;
  boardReady: boolean;
  entryActors: { entity: string; scale: number; hidden: boolean }[];
  entry: { light: number; lightStart: number | null; tileScales: number[] };
  labels: LabelDiagnostics;
  offworld: OffworldDiagnostics;
  celestialGrids: {
    bodies: {
      body: BodyId;
      root: string;
      tiles: number;
      visibility: number;
      revision: number;
      pending: boolean;
      radius: number;
      contentRadius: number;
      buffer: string;
      sample: { id: string; point: [number, number] | null }[];
    }[];
  };
  space: SpaceDiagnostics;
  focus: FocusTarget;
  menu: {
    ready: boolean;
    root: string | null;
    position: number[];
    rotation: number[];
    moon: { parts: number; center: number[]; scale: number } | null;
    warmFrames: number;
    warmCamera: boolean;
    materials: number;
  };
  lighting: {
    background: {
      size: number;
      mips: number;
      faces: number;
      format: string;
      bytes: number;
      cpuBytes: number;
    } | null;
    views: number;
    clusterBufferAllocations: number;
    clusterViews: number;
    maps: {
      id: string;
      size: number;
      mips: number;
      faces: number;
      format: string;
      bytes: number;
    }[];
  };

  atmosphere: {
    ready: boolean;
    bodies: number;
    uniforms: number;
    bytes: number;
    buffer: string | null;
    allocations: number;
    retirements: number;
    retired: number;
    writes: number;
    profiles: [number, number, number, number][] | null;
    sample: { id: string; entities: string[]; warmFrames: number }[];
  };
  audio: { sounds: number };
  nuclearDebris: {
    coordinate: [number, number, number];
    entity: string;
    position: number[];
    rotation: number[];
    scale: number[];
    tag: number;
  }[];
  blast: BlastDiagnostics;
  nuclearTimeline: NuclearTimelineDiagnostics;
  craters: CraterDiagnostics;
  step: number;
  settling: boolean;
  kit: KitDiagnostics;
  terrain: { revision: number; transitioning: boolean };
  camera: {
    framing: boolean;
    yaw: number;
    pitch: number;
    distance: number;
    hovered: string | null;
  };
  tiles: {
    id: string;
    entity: string;
    occupant: string | null;
    point: [number, number] | null;
  }[];
}
