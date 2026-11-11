import { expect, test } from "bun:test";
import { checkSource } from "./health";

test("a NAME= prefix in the value is caught and named", async () => {
  const r = await checkSource("ZIP_LINK", "ZIP_LINK=s3://bucket/downloads/x.zip");
  expect(r.ok).toBe(false);
  expect(r.detail).toContain('starts with "ZIP_LINK="');
});

test("missing, invalid and unsupported links", async () => {
  expect((await checkSource("ZIP_LINK", undefined)).detail).toBe("not set");
  expect((await checkSource("ZIP_LINK", "not a link")).detail).toContain("not a valid link");
  expect((await checkSource("ZIP_LINK", "ftp://x/y.zip")).detail).toContain('unsupported link type "ftp:"');
});

test("s3:// without credentials says which variables are missing", async () => {
  const saved = { ...process.env };
  for (const k of ["S3_ACCESS_KEY_ID", "AWS_ACCESS_KEY_ID", "S3_SECRET_ACCESS_KEY", "AWS_SECRET_ACCESS_KEY"]) delete process.env[k];
  try {
    const r = await checkSource("ZIP_LINK", "s3://bucket/downloads/x.zip");
    expect(r.ok).toBe(false);
    expect(r.detail).toBe("S3 credentials missing: S3_ACCESS_KEY_ID, S3_SECRET_ACCESS_KEY");
  } finally {
    Object.assign(process.env, saved);
  }
});

test("file:// links: present or not", async () => {
  expect((await checkSource("ZIP_LINK", new URL(import.meta.url).href)).ok).toBe(true);
  expect((await checkSource("ZIP_LINK", "file:///nope/missing.zip")).detail).toBe("file not found");
});
