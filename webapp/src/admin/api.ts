import { BACKEND_URL } from "@/online/config";
import type { Result, ServerProfile } from "@/online/api";

// The /admin page's calls (backend/src/api/admin.rs + the MCP switch, /settings/mcp). Same style as
// src/online/api.ts: shapes as the server sends them, and every call resolves to a Result, never throws.

export type Relationship = { other_profile_id: string; attitude: string };

// GET /admin/profiles: every character, retired ones too, with its outgoing relationships.
export type AdminProfile = ServerProfile & {
  retired: boolean;
  retired_at: string | null;
  relationships: Relationship[];
};

// What the create / edit forms send (PUT may send only some; `id` can't change after creation).
export type ProfileFields = {
  display_name: string;
  persona: string;
  voice: string;
  playstyle: string;
  sample_lines: string[];
  reference_quotes: string[];
};

export const MAX_QUOTES = 10;
export const MAX_PICTURE_BYTES = 2 * 1024 * 1024;
export const PICTURE_TYPES = ["image/jpeg", "image/png", "image/webp"];

const UNREACHABLE = "Can't reach the game server. Is it running?";

async function call<T>(path: string, token: string, init: { method?: string; json?: unknown; file?: Blob } = {}): Promise<Result<T>> {
  const headers: Record<string, string> = { Authorization: `Bearer ${token}` };
  let body: BodyInit | undefined;
  if (init.json !== undefined) {
    headers["Content-Type"] = "application/json";
    body = JSON.stringify(init.json);
  } else if (init.file) {
    headers["Content-Type"] = init.file.type || "application/octet-stream";
    body = init.file;
  }
  let res: Response;
  try {
    res = await fetch(BACKEND_URL + path, { method: init.method ?? "GET", headers, body });
  } catch {
    return { ok: false, status: 0, error: UNREACHABLE };
  }
  const text = await res.text();
  let json: unknown = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    // not JSON: fall back to the status text
  }
  if (!res.ok) {
    const error = (json as { error?: unknown } | null)?.error;
    return { ok: false, status: res.status, error: typeof error === "string" ? error : `${res.status} ${res.statusText}`.trim() };
  }
  return { ok: true, data: json as T };
}

const profile = (id: string) => `/admin/profiles/${encodeURIComponent(id)}`;

export const adminApi = {
  // The MCP switch (GET needs no login; PUT is admins only).
  mcp: (token: string) => call<{ enabled: boolean }>("/settings/mcp", token),
  setMcp: (token: string, enabled: boolean) => call<{ enabled: boolean }>("/settings/mcp", token, { method: "PUT", json: { enabled } }),

  profiles: (token: string) => call<AdminProfile[]>("/admin/profiles", token),
  create: (token: string, fields: ProfileFields & { id: string }) => call<AdminProfile>("/admin/profiles", token, { method: "POST", json: fields }),
  edit: (token: string, id: string, changes: Partial<ProfileFields> & { retired?: boolean }) =>
    call<AdminProfile>(profile(id), token, { method: "PUT", json: changes }),
  retire: (token: string, id: string) => call<AdminProfile>(profile(id), token, { method: "DELETE" }),
  restore: (token: string, id: string) => call<AdminProfile>(profile(id), token, { method: "PUT", json: { retired: false } }),
  relationships: (token: string, id: string, list: Relationship[]) =>
    call<AdminProfile>(`${profile(id)}/relationships`, token, { method: "PUT", json: list }),
  // The image file itself as the body (JPG, PNG or WebP, ≤ 2 MB); the profile comes back with its new `avatar`.
  uploadPicture: (token: string, id: string, file: Blob) => call<AdminProfile>(`${profile(id)}/avatar`, token, { method: "POST", file }),
};

// Why this file can't be a picture, or null (the server checks again).
export function pictureError(file: { type: string; size: number }): string | null {
  if (!PICTURE_TYPES.includes(file.type)) return "Pick a JPG, PNG or WebP image.";
  if (file.size > MAX_PICTURE_BYTES) return "Pictures must be 2 MB or smaller.";
  return null;
}

// A textarea, one entry per line → the list the server takes (blank lines dropped).
export const toLines = (text: string) => text.split("\n").map((l) => l.trim()).filter(Boolean);
