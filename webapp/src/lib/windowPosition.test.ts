import { describe, expect, test } from "bun:test";
import { clampWindowPosition } from "./windowPosition";

// A 1280×800 viewport under a 110 px header; a 350×450 chat window.
const area = { left: 0, top: 110, right: 1280, bottom: 800 };
const box = (x: number, y: number, w = 350, h = 450) => ({ x, y, w, h });

describe("clampWindowPosition", () => {
  test("a window inside the area stays where it is", () => {
    expect(clampWindowPosition(box(400, 200), area)).toEqual({ x: 400, y: 200 });
    expect(clampWindowPosition(box(930, 350), area)).toEqual({ x: 930, y: 350 }); // touching right + bottom
  });

  test("a window under the header (or above the viewport) comes down to just below it", () => {
    expect(clampWindowPosition(box(400, 50), area)).toEqual({ x: 400, y: 110 });
    expect(clampWindowPosition(box(400, -300), area)).toEqual({ x: 400, y: 110 });
  });

  test("a window off the left, right or bottom edge comes back fully into view", () => {
    expect(clampWindowPosition(box(-120, 200), area)).toEqual({ x: 0, y: 200 });
    expect(clampWindowPosition(box(1100, 200), area)).toEqual({ x: 930, y: 200 });
    expect(clampWindowPosition(box(400, 700), area)).toEqual({ x: 400, y: 350 });
    expect(clampWindowPosition(box(5000, 5000), area)).toEqual({ x: 930, y: 350 });
  });

  test("a window bigger than the area keeps its top-left (the title bar) in it", () => {
    const small = { left: 0, top: 110, right: 300, bottom: 400 }; // 300×290 under the header
    expect(clampWindowPosition(box(200, 300), small)).toEqual({ x: 0, y: 110 });
    expect(clampWindowPosition(box(-50, -50), small)).toEqual({ x: 0, y: 110 });
  });

  test("shrinking the viewport pulls a window near the bottom-right back in", () => {
    const at = box(900, 330); // fits 1280×800
    expect(clampWindowPosition(at, area)).toEqual({ x: 900, y: 330 });
    const smaller = { left: 0, top: 110, right: 1000, bottom: 650 };
    expect(clampWindowPosition(at, smaller)).toEqual({ x: 650, y: 200 });
  });

  test("a window that grows taller (content, un-minimize) is pushed up, never above the header", () => {
    expect(clampWindowPosition(box(400, 700, 350, 44), area)).toEqual({ x: 400, y: 700 }); // minimized bar
    expect(clampWindowPosition(box(400, 700, 350, 450), area)).toEqual({ x: 400, y: 350 });
    expect(clampWindowPosition(box(400, 120, 350, 900), area)).toEqual({ x: 400, y: 110 });
  });
});
