import { expect, test } from "bun:test";
import { Readable } from "node:stream";
import { readCsvRows } from "./csv";

const rows = async (text: string) => {
  const out: Record<string, string>[] = [];
  for await (const row of readCsvRows(Readable.from([text]))) out.push(row);
  return out;
};

test("headers are case-insensitive (an export's PARID reads as parid)", async () => {
  expect(await rows('"PARID","CurMktTot"\n"4002150015","1180000"\n')).toEqual([{ parid: "4002150015", curmkttot: "1180000" }]);
});

test("quoted commas, escaped quotes and empty fields", async () => {
  expect(await rows('a,b,c\n"x, y","say ""hi""",\n')).toEqual([{ a: "x, y", b: 'say "hi"', c: "" }]);
});
