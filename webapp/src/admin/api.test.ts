import { expect, test } from "bun:test";
import { MAX_PICTURE_BYTES, pictureError, toLines } from "./api";

test("textarea lines → the list the server takes", () => {
    expect(toLines("  one \n\n two\r\n")).toEqual(["one", "two"]);
    expect(toLines("")).toEqual([]);
});

test("pictures: JPG, PNG or WebP up to 2 MB", () => {
    expect(pictureError({ type: "image/png", size: MAX_PICTURE_BYTES })).toBeNull();
    expect(pictureError({ type: "image/webp", size: 10 })).toBeNull();
    expect(pictureError({ type: "image/gif", size: 10 })).toBe("Pick a JPG, PNG or WebP image.");
    expect(pictureError({ type: "image/jpeg", size: MAX_PICTURE_BYTES + 1 })).toBe("Pictures must be 2 MB or smaller.");
});
