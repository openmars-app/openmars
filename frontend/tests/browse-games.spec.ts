import { expect, test, type Page } from "@playwright/test";
import type { GameSummaryDto } from "../src/types/generated/api-types";

function game(name: string, activity?: GameSummaryDto["activity"], age = 0): GameSummaryDto {
  return {
    id: name,
    status: activity ? "active" : "lobby",
    hostPlayerId: "host",
    players: [
      { id: "host", name },
      { id: "guest", name: "Guest" },
    ],
    generation: 8,
    settings: {
      maxPlayers: 4,
      mapId: "tharsis",
      gameModeId: "classic",
      gameModeParameters: {},
      features: ["prelude"],
    },
    activity,
    lastActivityAt: activity ? Date.now() - age * 1000 : undefined,
    humanCount: 2,
    onlineCount: activity === "recent" ? 0 : 2,
    botCount: 0,
  };
}

async function openBrowser(page: Page, renderer: string) {
  await page.goto(`/join?renderer=${renderer}`);
  await expect(page.getByLabel("Search games")).toBeVisible();
  // Wait until the loading overlay releases input before advancing the browser clock.
  await page.getByLabel("Search games").click({ trial: true });
}

test("browse groups games, ranks seats and activity, and searches hidden players", async ({
  page,
}, info) => {
  const full = game("Avery");
  full.settings.maxPlayers = 2;
  const resume = game("Sana");
  resume.status = "active";
  resume.resumeLobby = { ready: 1, required: 2 };
  const old = game("Carmen", "dormant", 91000);
  old.players[1].name = "Kaito";
  const games: GameSummaryDto[] = [
    full,
    game("Hector", "idle", 530),
    resume,
    game("Bryn"),
    game("Lin", "inactive", 3900),
    old,
    { ...game("Mara", "stalled", 1450), onlineCount: 1, stallReason: "waiting" },
    game("Alex", "live", 30),
    game("Nico", "recent", 120),
  ];
  await page.route("**/api/v1/games", (route) => route.fulfill({ json: { games } }));
  await openBrowser(page, info.project.name === "engine" ? "webgpu" : "webgl2");
  const section = (name: string) => page.getByRole("region", { name, exact: true });
  await expect(section("Open lobbies").getByRole("heading", { level: 3 })).toHaveText([
    "Bryn",
    "Avery",
  ]);
  await expect(section("Open lobbies").getByRole("button", { name: "Full" })).toBeDisabled();
  await expect(section("Resume games")).toContainText("1/2 ready");
  await expect(section("Playing now").getByRole("heading", { level: 3 })).toHaveText([
    "Alex",
    "Nico",
    "Hector",
  ]);
  await expect(section("Stalled")).toContainText("Waiting for disconnected player");
  await expect(page.getByText("Carmen")).toHaveCount(0);
  await expect(page.getByText("Lin", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Show inactive games" }).click();
  await expect(page.getByText("Lin", { exact: true })).toBeVisible();
  const search = page.getByLabel("Search games");
  await search.focus();
  const searchTop = await search.evaluate((el) => el.getBoundingClientRect().top);
  await search.fill("kaito");
  await expect(page.getByRole("article")).toHaveCount(1);
  expect(await search.evaluate((el) => el.getBoundingClientRect().top)).toBeCloseTo(searchTop, 0);
  await expect(section("Dormant")).toContainText("Carmen");
  await search.clear();
  await expect(page.getByText("Lin", { exact: true })).toBeVisible();
  await expect(page.getByText("Carmen")).toHaveCount(0);
  await page.getByRole("button", { name: "Show dormant games" }).click();
  await expect(page.getByText("Carmen")).toBeVisible();
  expect(
    await page
      .getByRole("article")
      .evaluateAll((rows) => rows.every((row) => row.scrollWidth <= row.clientWidth + 1)),
  ).toBe(true);
});

test("refresh preserves a spectate draft and recovers after a network error", async ({
  page,
}, info) => {
  await page.clock.install();
  let failed = false;
  const games = [game("Amal", "live", 20)];
  await page.route("**/api/v1/games", (route) =>
    failed ? route.fulfill({ status: 503 }) : route.fulfill({ json: { games } }),
  );
  await openBrowser(page, info.project.name === "engine" ? "webgpu" : "webgl2");
  await page.getByLabel("Search games").fill("ama");
  await page.getByRole("button", { name: "Spectate", exact: true }).click();
  const input = page.getByPlaceholder("Enter your name");
  await input.fill("Morgan");
  failed = true;
  await page.clock.fastForward(30_000);
  await expect(page.getByText(/Refresh failed/)).toBeVisible();
  await expect(page.getByRole("article")).toContainText("Amal");
  await expect(input).toHaveValue("Morgan");
  failed = false;
  games[0].generation++;
  await page.clock.fastForward(30_000);
  await expect(page.getByText("Generation 9")).toBeVisible();
  await expect(page.getByText(/Refresh failed/)).toHaveCount(0);
  await expect(input).toHaveValue("Morgan");
  await expect(page.getByLabel("Search games")).toHaveValue("ama");
});

test("returning to Browse refreshes once and keeps the expanded list in place", async ({
  page,
}, info) => {
  await page.clock.install();
  let requests = 0;
  let delay = false;
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  const games = Array.from({ length: 16 }, (_, i) => game(`Player ${i + 1}`, "inactive", 3800 + i));
  await page.route("**/api/v1/games", async (route) => {
    requests++;
    if (delay) {
      await pending;
    }
    await route.fulfill({ json: { games } });
  });
  await openBrowser(page, info.project.name === "engine" ? "webgpu" : "webgl2");
  const button = page.getByRole("button", { name: "Show inactive games" });
  await button.focus();
  await button.press("Enter");
  const row = page.getByRole("article", { name: "Player 10", exact: true });
  await row.scrollIntoViewIfNeeded();
  const top = await row.evaluate((el) => el.getBoundingClientRect().top);
  const visibility = (hidden: boolean) =>
    page.evaluate((value) => {
      Object.defineProperty(document, "hidden", { configurable: true, value });
      document.dispatchEvent(new Event("visibilitychange"));
    }, hidden);
  const original = requests;
  await visibility(true);
  await page.clock.fastForward(61_000);
  expect(requests).toBe(original);
  delay = true;
  await visibility(false);
  await expect.poll(() => requests).toBe(original + 1);
  await page.getByRole("button", { name: "Refresh games" }).click();
  games[9].generation++;
  release();
  await expect(row).toContainText("Generation 9");
  expect(requests).toBe(original + 1);
  expect(await row.evaluate((el) => el.getBoundingClientRect().top)).toBeCloseTo(top, 0);
});
