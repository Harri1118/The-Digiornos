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

test("a missing required column fails before any row is read", async () => {
  const text = "parid,curmkttot\n1,100\n";
  const read = async () => { for await (const _ of readCsvRows(Readable.from([text]), ["parid", "curtaxclass"])) {} };
  expect(read()).rejects.toThrow("CSV is missing required column(s): curtaxclass (it has: parid, curmkttot)");
});

test("required columns match case-insensitively", async () => {
  const out: Record<string, string>[] = [];
  for await (const row of readCsvRows(Readable.from(["PARID,CurTaxClass\n1,2A\n"]), ["parid", "curtaxclass"])) out.push(row);
  expect(out).toEqual([{ parid: "1", curtaxclass: "2A" }]);
});
