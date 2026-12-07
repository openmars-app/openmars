import { describe, expect, test } from "bun:test";
import { deepClone, findChangedPaths, shareUnchanged } from "../../src/utils/deepCompare";

function snapshot() {
  return {
    board: {
      tiles: [
        { id: "0,0,0", occupant: null as null | string },
        { id: "1,0,-1", occupant: null as null | string },
      ],
    },
    currentPlayer: {
      pendingTileSelection: null as null | { availableHexes: string[] },
      cards: [
        {
          id: "first",
          available: true,
          effectiveCost: 12,
          behaviors: [{ outputs: [{ type: "plant", amount: 2 }] }],
        },
        { id: "second", available: true, effectiveCost: 7, behaviors: [] },
      ],
    },
  };
}

describe("authoritative snapshot sharing", () => {
  test("tile selection retains unchanged card data and its cached behavior layouts", () => {
    const previous = snapshot();
    const received = structuredClone(previous);
    received.currentPlayer.pendingTileSelection = { availableHexes: ["0,0,0"] };
    const shared = shareUnchanged(previous, received);
    expect(shared).toEqual(received);
    expect(shared.currentPlayer).not.toBe(previous.currentPlayer);
    expect(shared.currentPlayer.cards).toBe(previous.currentPlayer.cards);
    expect(shared.currentPlayer.cards[0].behaviors).toBe(previous.currentPlayer.cards[0].behaviors);
    expect(shared.board).toBe(previous.board);
    expect(previous.currentPlayer.pendingTileSelection).toBeNull();
  });

  test("placement replaces the affected tile while keeping its neighbours", () => {
    const previous = snapshot();
    const received = structuredClone(previous);
    received.board.tiles[0].occupant = "city-tile";
    const shared = shareUnchanged(previous, received);
    expect(shared).toEqual(received);
    expect(shared.board.tiles[0]).not.toBe(previous.board.tiles[0]);
    expect(shared.board.tiles[1]).toBe(previous.board.tiles[1]);
    expect(shared.currentPlayer).toBe(previous.currentPlayer);
    expect(previous.board.tiles[0].occupant).toBeNull();
  });

  test("affordability changes invalidate the card without replacing static behavior data", () => {
    const previous = snapshot();
    const received = structuredClone(previous);
    received.currentPlayer.cards[0].available = false;
    received.currentPlayer.cards[0].effectiveCost = 9;
    const shared = shareUnchanged(previous, received);
    expect(shared.currentPlayer.cards[0]).not.toBe(previous.currentPlayer.cards[0]);
    expect(shared.currentPlayer.cards[0].available).toBe(false);
    expect(shared.currentPlayer.cards[0].effectiveCost).toBe(9);
    expect(shared.currentPlayer.cards[0].behaviors).toBe(previous.currentPlayer.cards[0].behaviors);
    expect(shared.currentPlayer.cards[1]).toBe(previous.currentPlayer.cards[1]);
  });

  test("change highlighting reports the same paths while reusing immutable snapshots", () => {
    const previous = snapshot();
    const received = structuredClone(previous);
    received.board.tiles[1].occupant = "city-tile";
    received.currentPlayer.cards[0].available = false;
    const shared = shareUnchanged(previous, received);
    expect([...findChangedPaths(previous, shared)].sort()).toEqual(
      [...findChangedPaths(deepClone(previous), received)].sort(),
    );
    expect(shared.board.tiles[0]).toBe(previous.board.tiles[0]);
    expect(shared.currentPlayer.cards[0].behaviors).toBe(previous.currentPlayer.cards[0].behaviors);
    expect(previous.board.tiles[1].occupant).toBeNull();
  });

  test("removals, array order and container changes retain the received values", () => {
    const previous = { values: [{ id: "a" }, { id: "b" }], optional: true };
    const received = { values: [{ id: "b" }] };
    const shared = shareUnchanged<Record<string, unknown>>(previous, received);
    expect(shared).toEqual(received);
    expect(Object.hasOwn(shared, "optional")).toBe(false);
    expect(shareUnchanged<unknown>([1, 2], { 0: 1, 1: 2 })).toEqual({ 0: 1, 1: 2 });
    expect(shareUnchanged(previous, structuredClone(previous))).toBe(previous);
  });

  test("JSON property names cannot modify the shared object's prototype", () => {
    const received = JSON.parse('{"__proto__":{"marker":true}}');
    const shared = shareUnchanged({}, received);
    expect(shared).toEqual(received);
    expect(Object.hasOwn(shared, "__proto__")).toBe(true);
    expect(Object.getPrototypeOf(shared)).toBe(Object.prototype);
    expect(Reflect.get({}, "marker")).toBeUndefined();
  });
});
