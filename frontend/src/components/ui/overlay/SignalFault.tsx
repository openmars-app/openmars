import { useEffect, useRef, useState } from "react";
import { useEngineStore } from "@/stores/engineStore.ts";
import { useVisualTuningStore } from "@/stores/visualTuningStore.ts";

const ACTIVE_CLASS = "signal-fault";
// The split flares twice per cycle, as a failing signal would: first about 1.5 s in, then 8 s later
const CYCLE_SECONDS = 17;
const KEY_TIMES = "0;0.09;0.098;0.11;0.125;0.56;0.567;0.58;0.59";
const FLARE_SCALE = [1, 5, 2.5, 7, 1, 4, 8, 3, 1];
const RED_ONLY = "1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0";
const GREEN_ONLY = "0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0";
const BLUE_ONLY = "0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0";

function flareValues(splitPx: number): string {
  return FLARE_SCALE.map((scale) => scale * splitPx).join(";");
}

/**
 * Intermittent red/blue separation over the world and the main-menu logo, shown before a game
 * starts. It is the one look effect done in the page, because the logo is not part of the world.
 */
export default function SignalFault() {
  const splitPx = useVisualTuningStore((state) => state.tuning.faultSplitPx);
  const worldReady = useEngineStore((state) => state.status.phase === "ready");
  const filters = useRef<SVGSVGElement>(null);
  const [animated] = useState(() => !window.matchMedia("(prefers-reduced-motion: reduce)").matches);

  useEffect(() => {
    const root = document.documentElement;
    root.classList.add(ACTIVE_CLASS);
    return () => root.classList.remove(ACTIVE_CLASS);
  }, []);

  // Restart the cycle when the world appears, so its first flare is seen and not spent loading
  useEffect(() => {
    if (worldReady) {
      filters.current?.setCurrentTime(0);
    }
  }, [worldReady]);

  const flare = (direction: 1 | -1) =>
    animated && (
      <animate
        attributeName="dx"
        calcMode="discrete"
        dur={`${CYCLE_SECONDS}s`}
        repeatCount="indefinite"
        keyTimes={KEY_TIMES}
        values={flareValues(direction * splitPx)}
      />
    );

  return (
    <svg ref={filters} className="absolute" width="0" height="0" aria-hidden="true">
      <filter
        id="signal-fault"
        colorInterpolationFilters="sRGB"
        x="-0.05"
        y="0"
        width="1.1"
        height="1"
      >
        <feColorMatrix in="SourceGraphic" type="matrix" values={RED_ONLY} result="red" />
        <feOffset in="red" dx={splitPx} result="redShifted">
          {flare(1)}
        </feOffset>
        <feColorMatrix in="SourceGraphic" type="matrix" values={GREEN_ONLY} result="green" />
        <feColorMatrix in="SourceGraphic" type="matrix" values={BLUE_ONLY} result="blue" />
        <feOffset in="blue" dx={-splitPx} result="blueShifted">
          {flare(-1)}
        </feOffset>
        <feBlend in="redShifted" in2="green" mode="screen" result="redGreen" />
        <feBlend in="redGreen" in2="blueShifted" mode="screen" />
      </filter>
    </svg>
  );
}
