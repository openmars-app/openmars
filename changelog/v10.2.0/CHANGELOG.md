Highlights since v10.1.0.

## Added

- The server checks for expired games every five minutes. Set
  `OPENMARS_CLEANUP_COMPLETED_AFTER` and `OPENMARS_CLEANUP_DORMANT_AFTER`
  to override the defaults of 24h and 168h.
- The GitHub App needs write access to contents in the private
  `reports` repository under the same owner to store attachments.

## Changed

- `GET /api/v1/games` returns summaries with player counts and activity
  instead of full game states. `lastActivityAt` uses Unix milliseconds.
- `POST /api/v1/bugs` now requires multipart form data. Send JSON in
  `report`, images in `screenshot` and a gzipped snapshot in `gameState`.
- Issues use the `player-report` label and show the version and server.

## Fixed

- Deleting a game now releases its history and logs. Old lobby entries
  no longer keep deleted games in memory.
