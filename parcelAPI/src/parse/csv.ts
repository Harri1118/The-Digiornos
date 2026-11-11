import { createInterface } from "node:readline";
import type { Readable } from "node:stream";

// Yields every CSV row as { column name: value }, reading the stream line by line (the file is
// never loaded whole). Handles quoted values, "" escapes and quoted values spanning lines.
// Empty fields come back as "".
export async function* readCsvRows(stream: Readable): AsyncGenerator<Record<string, string>> {
  const lines = createInterface({ input: stream, crlfDelay: Infinity });
  let header: string[] | null = null;
  let pending = "";
  for await (const line of lines) {
    pending = pending ? `${pending}\n${line}` : line;
    if (countQuotes(pending) % 2 === 1) continue; // a quoted value continues on the next line
    const values = parseCsvLine(pending);
    pending = "";
    if (!header) {
      header = values.map((name) => name.trim().toLowerCase()); // "PARID" and "parid" read the same
      continue;
    }
    const row: Record<string, string> = {};
    header.forEach((name, i) => { row[name] = values[i] ?? ""; });
    yield row;
  }
  if (pending) throw new Error("CSV ended inside a quoted value");
}

function countQuotes(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 34) count++;
  return count;
}

function parseCsvLine(line: string): string[] {
  const values: string[] = [];
  let value = "";
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quoted) {
      if (ch === '"' && line[i + 1] === '"') { value += '"'; i++; }
      else if (ch === '"') quoted = false;
      else value += ch;
    } else if (ch === '"') {
      quoted = true;
    } else if (ch === ",") {
      values.push(value);
      value = "";
    } else {
      value += ch;
    }
  }
  values.push(value);
  return values;
}
