import { useState } from "react";
import GameButton from "@/components/ui/buttons/GameButton.tsx";
import { Z_INDEX } from "@/constants/zIndex.ts";
import {
  DEFAULT_VISUAL_TUNING,
  useVisualTuningStore,
  type VisualTuning,
} from "@/stores/visualTuningStore.ts";

interface Control {
  key: keyof VisualTuning;
  label: string;
  min: number;
  max: number;
  step: number;
}

const GROUPS: { title: string; controls: Control[] }[] = [
  {
    title: "Atmosphere",
    controls: [
      { key: "atmosphereThickness", label: "Thickness", min: 0.25, max: 6, step: 0.05 },
      { key: "atmosphereHaze", label: "Haze density", min: 0, max: 4, step: 0.05 },
      { key: "atmosphereHalo", label: "Halo glow", min: 0, max: 4, step: 0.05 },
      { key: "topFillLight", label: "Top fill light", min: 0, max: 1.5, step: 0.05 },
    ],
  },
  {
    title: "Camera",
    controls: [
      { key: "sunRadiance", label: "Sun brightness", min: 1, max: 12, step: 0.1 },
      { key: "bloom", label: "Bloom", min: 0, max: 1, step: 0.01 },
      { key: "bloomThreshold", label: "Bloom threshold", min: 0, max: 1.5, step: 0.01 },
      { key: "vignette", label: "Vignette", min: 0, max: 1, step: 0.01 },
    ],
  },
  {
    title: "Before the game",
    controls: [{ key: "faultSplitPx", label: "Colour fault", min: 0, max: 3, step: 0.1 }],
  },
];

const sliderClass =
  "w-full h-6 bg-transparent appearance-none cursor-pointer [&::-webkit-slider-runnable-track]:h-1 [&::-webkit-slider-runnable-track]:bg-white/20 [&::-webkit-slider-runnable-track]:rounded-full [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:w-4 [&::-webkit-slider-thumb]:h-4 [&::-webkit-slider-thumb]:-mt-1.5 [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:bg-white [&::-moz-range-track]:h-1 [&::-moz-range-track]:bg-white/20 [&::-moz-range-thumb]:w-4 [&::-moz-range-thumb]:h-4 [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-0 [&::-moz-range-thumb]:bg-white";

/** Temporary sliders for tuning the experimental main-menu look. */
export default function VisualTuningPanel() {
  const tuning = useVisualTuningStore((state) => state.tuning);
  const setValue = useVisualTuningStore((state) => state.setValue);
  const reset = useVisualTuningStore((state) => state.reset);
  const [open, setOpen] = useState(true);

  return (
    <div
      className="fixed left-4 top-4 max-h-[calc(100dvh-2rem)] w-64 overflow-y-auto rounded border border-white/15 bg-black/80 p-3 text-white compact:hidden"
      style={{ zIndex: Z_INDEX.DEBUG_WINDOWS }}
    >
      <div className="flex items-center justify-between gap-2">
        <span className="font-orbitron text-xs whitespace-nowrap text-white/70">TUNING</span>
        <div className="flex gap-1">
          <GameButton emphasis="quiet" size="xs" onClick={reset}>
            Reset
          </GameButton>
          <GameButton emphasis="quiet" size="xs" onClick={() => setOpen((value) => !value)}>
            {open ? "Hide" : "Show"}
          </GameButton>
        </div>
      </div>
      {open &&
        GROUPS.map((group) => (
          <fieldset key={group.title} className="mt-3">
            <legend className="font-orbitron text-[11px] tracking-widest text-white/50">
              {group.title.toUpperCase()}
            </legend>
            {group.controls.map(({ key, label, min, max, step }) => {
              const id = `visual-tuning-${key}`;
              const display = tuning[key].toFixed(step < 0.01 ? 3 : 2);
              const changed = tuning[key] !== DEFAULT_VISUAL_TUNING[key];
              return (
                <div key={key} className="mt-1">
                  <label htmlFor={id} className="flex items-center justify-between text-xs">
                    <span>{label}</span>
                    <output className={changed ? "tabular-nums" : "tabular-nums text-white/50"}>
                      {display}
                    </output>
                  </label>
                  <input
                    id={id}
                    type="range"
                    min={min}
                    max={max}
                    step={step}
                    value={tuning[key]}
                    aria-valuetext={display}
                    className={sliderClass}
                    onChange={(event) => setValue(key, Number(event.target.value))}
                  />
                </div>
              );
            })}
          </fieldset>
        ))}
    </div>
  );
}
