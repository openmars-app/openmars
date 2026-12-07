import GameButton from "@/components/ui/buttons/GameButton";
import GameIcon from "@/components/ui/display/GameIcon";
import type { PlaceableTileTypeDto } from "@/types/generated/api-types";

const TILE_ICONS: Record<string, string> = {
  city: "city-tile",
  greenery: "greenery-tile",
  ocean: "ocean-tile",
  "commercial-district": "commerce",
  "natural-preserve": "preserve",
  "ecological-zone": "ecozone",
  mining: "mine",
  colony: "colony",
  "world-tree": "tree",
  "industrial-center": "industry",
  volcano: "volcano-tile",
  "nuclear-zone": "nuclear",
  mohole: "mohole",
  restricted: "restricted",
  "land-claim": "land-claim",
  clear: "clear-tile",
};
const GROUP_ORDER = ["Terrain", "Settlements", "Nature", "Industry", "City presets", "Tools"];
export function tilePickerKey(tile: PlaceableTileTypeDto) {
  return tile.cardId ? `${tile.type}:${tile.cardId}` : tile.type;
}

export default function TilePicker({
  tiles,
  disabled = false,
  pending,
  onSelect,
}: {
  tiles: PlaceableTileTypeDto[];
  disabled?: boolean;
  pending?: string;
  onSelect: (tile: PlaceableTileTypeDto) => void;
}) {
  const labels = [...new Set(tiles.map((tile) => tile.group))].sort(
    (a, b) => GROUP_ORDER.indexOf(a) - GROUP_ORDER.indexOf(b),
  );
  return (
    <div className="flex flex-col gap-5">
      {labels.map((label) => (
        <section key={label} aria-label={label}>
          <h3 className="mb-2 flex items-center gap-3 text-[11px] font-normal text-slate-400">
            <span>{label}</span>
            <span aria-hidden="true" className="h-px flex-1 bg-white/10" />
          </h3>
          <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,145px),1fr))] gap-2">
            {tiles
              .filter((tile) => tile.group === label)
              .map((tile) => {
                const key = tilePickerKey(tile);
                return (
                  <GameButton
                    key={key}
                    emphasis="quiet"
                    size="sm"
                    disabled={disabled || !!pending}
                    loading={pending === key}
                    className="min-h-11 !justify-start !gap-2.5 border border-white/15 !px-3 !py-2 !text-left !text-[11px] !text-slate-200 hover:!border-blue-400/60 hover:!bg-blue-400/10 focus-visible:!outline-2 focus-visible:!outline-offset-2 focus-visible:!outline-blue-400"
                    onClick={() => onSelect(tile)}
                  >
                    <span aria-hidden="true" className="inline-flex shrink-0">
                      <GameIcon
                        iconType={TILE_ICONS[tile.type] ?? "tile-placement"}
                        size="behavior"
                        className="[--behavior-icon-size:20px]"
                      />
                    </span>
                    <span className="min-w-0 whitespace-normal leading-snug">{tile.label}</span>
                  </GameButton>
                );
              })}
          </div>
        </section>
      ))}
    </div>
  );
}
