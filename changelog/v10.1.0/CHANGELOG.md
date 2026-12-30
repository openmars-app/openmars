Highlights since v10.0.0.

## Added

- The main menu uses the in-game reporting API without attaching
  game state.
- A board game notice follows release notes. The browser remembers
  dismissal across versions.

## Changed

- The menu starts before board assets load. Up to six downloads run
  in parallel and store responses in Cache Storage when available.
- Game startup reuses the pending downloads and limits how much
  data waits in memory for installation.
- Game creation and feedback use client validation without native
  browser prompts.
