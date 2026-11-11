import { expect, test } from "bun:test";
import { findEntry } from "./zipEntries";

test("findEntry skips macOS Finder's hidden copies", () => {
  const names = ["__MACOSX/._8y4t-faws.csv", "__MACOSX/", "._8y4t-faws.csv", "8y4t-faws.csv"];
  expect(findEntry(names, ".csv")).toBe("8y4t-faws.csv");
  expect(findEntry(["MapPLUTO.DBF", "__MACOSX/._MapPLUTO.dbf"], ".dbf")).toBe("MapPLUTO.DBF");
  expect(findEntry(["__MACOSX/._x.csv"], ".csv")).toBeUndefined();
});
