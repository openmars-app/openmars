import { create } from "zustand";

/** Experimental look settings, adjusted live from the tuning panel. */
export interface VisualTuning {
  /** Multiplier on how far each atmosphere reaches above its surface */
  atmosphereThickness: number;
  /** Multiplier on atmosphere density, which drives both surface haze and halo */
  atmosphereHaze: number;
  /** Multiplier on the glow outside the limb only */
  atmosphereHalo: number;
  /** Strength of the extra light that falls on every surface from straight above; 1 is as authored */
  topFillLight: number;
  /** Multiplier on the sun's own brightness; above one it outshines white and gathers the bloom */
  sunRadiance: number;
  /** Share of bright light the world camera scatters around its source */
  bloom: number;
  /** Brightness a pixel must exceed before it blooms */
  bloomThreshold: number;
  /** Darkening of the world towards the corners of the view */
  vignette: number;
  /** Resting red/blue separation before a game starts, multiplied during a fault */
  faultSplitPx: number;
}

export const DEFAULT_VISUAL_TUNING: VisualTuning = {
  atmosphereThickness: 0.85,
  atmosphereHaze: 0.65,
  atmosphereHalo: 1,
  topFillLight: 0,
  sunRadiance: 4,
  bloom: 0.15,
  bloomThreshold: 0,
  vignette: 0.3,
  faultSplitPx: 0.8,
};

interface VisualTuningState {
  tuning: VisualTuning;
  setValue: (key: keyof VisualTuning, value: number) => void;
  reset: () => void;
}

export const useVisualTuningStore = create<VisualTuningState>((set) => ({
  tuning: DEFAULT_VISUAL_TUNING,
  setValue: (key, value) => set((state) => ({ tuning: { ...state.tuning, [key]: value } })),
  reset: () => set({ tuning: DEFAULT_VISUAL_TUNING }),
}));
