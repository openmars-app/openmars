Highlights since v9.0.0.

## Added

- The scene catalog describes 190 models with footprints, attachment
  sockets and levels of detail. Tile layouts use the catalog to place
  buildings, vegetation and special sites.
- Colony destinations link the game state to surface ports and trade
  ships. Landing pads, service lanes and operations buildings share
  the same docking layout.
- A layout worker prepares tile instances outside the render loop.
- Development games expose card-specific tile presets in the tile
  picker. Spectator snapshots receive only public tile types.

## Changed

- Save files use format version 2 to preserve tile appearance and queued
  placement choices. Format version 1 requires a matching server.
- Tile appearance travels with the board state and survives save and
  restore. Cards can specify the appearance of the tile they place.
- Travel groups moons under their parent planet and keeps their
  positions fixed in the arrival view.
- The renderer no longer spawns asteroid flybys for asteroid cards
  and the Asteroid standard project.

## Fixed

- The gateway validates world assets against their decoded file size,
  including when the server compresses the response.
- Automatic renderer recovery retains the camera and tries WebGL2 if
  WebGPU recovery fails.
- Connected ice oceans and excavated sites retain their boundaries
  as the camera moves. Close views retain detail in the regolith.
- Window lights use filtered emission to reduce shimmer during camera
  movement.
- Save validation handles cards added through admin commands and
  rejects conflicting card locations in ordinary play.
- The desktop placement prompt appears while a tile selection is
  pending.

## Build

- Pinned patches to Bevy and wgpu bound mesh uploads and cache browser
  capability probes. The inspector uses a separate Vite cache.
- The asset pipeline imports shared model materials, validates kit
  metadata and builds the models at their authored levels of detail.
