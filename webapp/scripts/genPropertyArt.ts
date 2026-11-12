// Draws the property pictures: 10 property types × 3 states (intact, enhanced, burnt), 64×64 pixel art,
// into src/assets/property-art/<type-slug>-<state>.svg. The 11th type, "One & two family homes", uses the
// hand-made src/assets/house*.svg and isn't drawn here. src/data/propertyArt.ts maps types to files.
//
//   Run from webapp/:  bun scripts/genPropertyArt.ts
//
// Deterministic (seeded per file): rerunning without edits rewrites identical files.
// Same format as house.svg: viewBox 0 0 64 64, shown at 256 px, crispEdges, one <path> per colour, a <title>.
//
// How a picture is made: each scene draws its intact subject with palette *keys* ("brn", "glass"…), not
// colours. Every state then resolves the same key grid with its own colours (lit windows when enhanced,
// charred when burnt), so outlines line up when a property's state changes. On top of that:
//   enhanced: the scene's own upgrades (flowers, trim, lights) + sparkles;
//   burnt:    soot above windows, flames in them, char noise, a caved-in roofline, embers, smoke.
// A scene branches on the state only where the shape itself has to change (bare trees, car wrecks…).

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const W = 64;
type State = "intact" | "enhanced" | "burnt";
const STATES: State[] = ["intact", "enhanced", "burnt"];

// ---------- palette ----------
// kind drives the default state colours: glass lights up when enhanced and goes black when burnt,
// plants die, ground scorches, anything else chars. `en` / `bu` override the enhanced / burnt colour.
type Kind = "solid" | "glass" | "light" | "plant" | "ground";
type Swatch = { hex: string; kind?: Kind; en?: string; bu?: string };

const PAL: Record<string, Swatch> = {
    // shared with house.svg
    out: { hex: "#2b2d42", bu: "#1a171b" },
    dark: { hex: "#33364d", bu: "#1c1a20" },
    slate: { hex: "#3d405b", bu: "#26242b" },
    slate2: { hex: "#4a4e69" },
    slate3: { hex: "#5f6380" },
    slate4: { hex: "#6c6f8a" },
    cream: { hex: "#f4e9d8", en: "#fdfaf2" },
    stone: { hex: "#e8e4dc", en: "#f1ede4" },
    stoneSh: { hex: "#b9b4ab" },
    stoneDk: { hex: "#8d8a86" },
    glass: { hex: "#c9c3d6", kind: "glass", en: "#ffd98a" },
    glassHi: { hex: "#f4e9d8", kind: "glass", en: "#fff0b3" },
    glassDk: { hex: "#9a96b0", kind: "glass", en: "#f0b762" },
    lamp: { hex: "#f2c38b", kind: "light", en: "#ffd35c" },
    lampHi: { hex: "#fff0b3", kind: "light", en: "#fff4cf" },
    red: { hex: "#c8505a" },
    redHi: { hex: "#da6f78" },
    redSh: { hex: "#a63d4a" },
    redDk: { hex: "#9e3a46" },
    leaf: { hex: "#5b7d5a", kind: "plant", en: "#5c9a4c" },
    leafHi: { hex: "#7a9c6e", kind: "plant", en: "#88b66c" },
    leafSh: { hex: "#46684f", kind: "plant", en: "#467a45" },
    leafDk: { hex: "#34503f", kind: "plant", en: "#30583a" },
    grass: { hex: "#7a9c6e", kind: "ground", en: "#88b66c", bu: "#3f3b38" },
    grassSh: { hex: "#5b7d5a", kind: "ground", en: "#5f9150", bu: "#2e2622" },
    grassDk: { hex: "#3f5e4a", kind: "ground", en: "#467a45", bu: "#1c1a20" },
    walk: { hex: "#a8a6a0", kind: "ground", bu: "#55514d" },
    walkHi: { hex: "#bdbab3", kind: "ground", bu: "#6a6661" },
    walkSh: { hex: "#8d8a86", kind: "ground", bu: "#4f4a45" },
    curb: { hex: "#6f6c69", kind: "ground", bu: "#3f3b38" },
    gutter: { hex: "#55524f", kind: "ground", bu: "#2e2622" },
    // brownstone
    brn: { hex: "#8a5a44", en: "#9a6448" },
    brnHi: { hex: "#a5715a", en: "#b57e60" },
    brnSh: { hex: "#6e4434", en: "#7a4a36" },
    brnDk: { hex: "#4f3027" },
    // limestone (apartment tower)
    lime: { hex: "#d6cfc0", en: "#e2dccd" },
    limeHi: { hex: "#e8e2d4", en: "#f1ece0" },
    limeSh: { hex: "#b3aa98", en: "#bdb4a2" },
    limeDk: { hex: "#8f8676" },
    // ochre brick (corner bodega)
    och: { hex: "#d4a95a", en: "#e2b866" },
    ochHi: { hex: "#e6c27c", en: "#f0d08a" },
    ochSh: { hex: "#b08640", en: "#bf924a" },
    ochDk: { hex: "#8a6630" },
    // office glass
    og: { hex: "#5d84a2", kind: "glass", en: "#6fa3c8", bu: "#2e2a33" },
    ogHi: { hex: "#9cc3dc", kind: "glass", en: "#c4e2f2", bu: "#55514d" },
    ogSh: { hex: "#41627e", kind: "glass", en: "#4d7da0" },
    ogDk: { hex: "#33506a" },
    // metal
    steel: { hex: "#8d8a86" },
    steelHi: { hex: "#a8a6a0" },
    steelSh: { hex: "#6f6c69" },
    steelDk: { hex: "#55524f" },
    cor: { hex: "#6f8299", en: "#7a93b0" },
    corHi: { hex: "#8a9cb2", en: "#97aec8" },
    corSh: { hex: "#56677d", en: "#5d7390" },
    el: { hex: "#4f7a5a", en: "#3f8a5e" },
    elHi: { hex: "#6a9672", en: "#5cae7a" },
    elSh: { hex: "#3a5c44", en: "#2e6a48" },
    sil: { hex: "#c8ccd4", en: "#dde2ea" },
    silHi: { hex: "#e6e9ee", en: "#f6f8fb" },
    silSh: { hex: "#9aa0ab", en: "#aab1bd" },
    // wood, dirt, asphalt
    wood: { hex: "#8a5a3c", en: "#9a6a44" },
    woodHi: { hex: "#a8744e", en: "#c27a3c" },
    woodSh: { hex: "#6e4630" },
    trunk: { hex: "#6e4630" },
    trunkSh: { hex: "#4f3324" },
    dirt: { hex: "#8a6a4a", kind: "ground", bu: "#3a2d22" },
    dirtHi: { hex: "#a5845e", kind: "ground", bu: "#4d3d31" },
    dirtSh: { hex: "#6e5236", kind: "ground", bu: "#2b2327" },
    gravel: { hex: "#c9b99a", kind: "ground", en: "#ddd0b4", bu: "#4f4a45" },
    gravelSh: { hex: "#a8987a", kind: "ground", en: "#c2b393", bu: "#3f3b38" },
    asph: { hex: "#4a4b55", kind: "ground", en: "#383943", bu: "#26242b" },
    asphHi: { hex: "#5a5b66", kind: "ground", en: "#43444f", bu: "#3a363d" },
    paint: { hex: "#e8e4dc", kind: "ground", en: "#ffffff", bu: "#6e6873" },
    paintY: { hex: "#f0c048", kind: "ground", en: "#ffd35c", bu: "#6b5638" },
    // accents
    gold: { hex: "#f0c048", en: "#ffd35c" },
    goldSh: { hex: "#b8862c" },
    awR: { hex: "#d0453f", en: "#e0504a" },
    awRSh: { hex: "#a5332f" },
    awG: { hex: "#2e7a66", en: "#37846d" },
    awGSh: { hex: "#1f5a4b" },
    flagB: { hex: "#33506a" },
    signB: { hex: "#3b6fb6", en: "#4680d0" },
    signBSh: { hex: "#2c5490" },
    purple: { hex: "#8e4fa8" },
    taxi: { hex: "#f0c048", en: "#ffd35c" },
    taxiSh: { hex: "#c99a2a" },
    carB: { hex: "#5d84a2", en: "#4f8fc4" },
    carBSh: { hex: "#41627e" },
    globe: { hex: "#5c9a4c", kind: "light", en: "#8ee07a" },
    tire: { hex: "#26242b", bu: "#141217" },
};

const kindOf = (k: string): Kind | "fx" => (k.startsWith("#") ? "fx" : PAL[k]?.kind ?? "solid");

const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as [number, number, number];
const toHex = (c: number[]) => "#" + c.map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, "0")).join("");
// Burnt default: desaturated, darkened, a little warm (red brick #c8505a → #573031, cream → sooty grey).
function char(hex: string) {
    const [r, g, b] = rgb(hex);
    const l = 0.3 * r + 0.59 * g + 0.11 * b;
    return toHex([(r * 0.55 + l * 0.45) * 0.5 + 6, (g * 0.55 + l * 0.45) * 0.5, (b * 0.55 + l * 0.45) * 0.5 - 2]);
}
// Burnt plants: dead brown, by brightness.
function deadPlant(hex: string) {
    const [r, g, b] = rgb(hex);
    const l = 0.3 * r + 0.59 * g + 0.11 * b;
    return l > 130 ? "#6b5638" : l > 100 ? "#4a3b2c" : l > 75 ? "#3a2d22" : "#2e2622";
}

function resolve(k: string, s: State, scene: Scene): string {
    if (k.startsWith("#")) return k;
    const base = PAL[k];
    if (!base) throw new Error(`unknown palette key ${k}`);
    const sw = { ...base, ...scene.pal?.[k] };
    if (s === "intact") return sw.hex;
    if (s === "enhanced") return sw.en ?? sw.hex;
    if (sw.bu) return sw.bu;
    if (sw.kind === "glass") return "#141217";
    if (sw.kind === "light") return "#1c1a20";
    if (sw.kind === "plant") return deadPlant(sw.hex);
    return char(sw.hex);
}

// Effect colours (literals, never remapped).
const SOOT = ["#0b0a0d", "#141217", "#1c1a20"];
const FLAME = ["#f97316", "#dc2626", "#fbbf24"];
const SMOKE = ["#5e5964", "#7a7580", "#99949f", "#b7b3bd", "#d4d0d8"].map((h) => h + "/0.9");
const CLOUD = "#f5f5f5/0.85";
const CLOUD_SH = "#d8d8e0/0.85";

// ---------- canvas ----------
// 3×5 letters for signs.
const FONT: Record<string, string[]> = {
    A: ["010", "101", "111", "101", "101"], B: ["110", "101", "110", "101", "110"], D: ["110", "101", "101", "101", "110"],
    E: ["111", "100", "110", "100", "111"], F: ["111", "100", "110", "100", "100"], I: ["111", "010", "010", "010", "111"],
    L: ["100", "100", "100", "100", "111"], O: ["111", "101", "101", "101", "111"], R: ["110", "101", "110", "101", "101"],
    S: ["011", "100", "010", "001", "110"], H: ["101", "101", "111", "101", "101"],
    "2": ["110", "001", "010", "100", "111"], "4": ["101", "101", "111", "001", "001"], Y: ["101", "101", "010", "010", "010"], P: ["110", "101", "110", "100", "100"],
};

class Canvas {
    p: (string | null)[] = new Array(W * W).fill(null);
    get(x: number, y: number) { return x >= 0 && y >= 0 && x < W && y < W ? this.p[y * W + x] ?? null : null; }
    set(x: number, y: number, k: string | null) {
        x = Math.round(x); y = Math.round(y);
        if (x >= 0 && y >= 0 && x < W && y < W) this.p[y * W + x] = k;
    }
    rect(x: number, y: number, w: number, h: number, k: string | null) {
        for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) this.set(x + i, y + j, k);
    }
    hline(x: number, y: number, w: number, k: string) { this.rect(x, y, w, 1, k); }
    vline(x: number, y: number, h: number, k: string) { this.rect(x, y, 1, h, k); }
    frame(x: number, y: number, w: number, h: number, k: string) {
        this.hline(x, y, w, k); this.hline(x, y + h - 1, w, k); this.vline(x, y, h, k); this.vline(x + w - 1, y, h, k);
    }
    line(x0: number, y0: number, x1: number, y1: number, k: string) {
        const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0), 1);
        for (let i = 0; i <= n; i++) this.set(x0 + ((x1 - x0) * i) / n, y0 + ((y1 - y0) * i) / n, k);
    }
    disc(cx: number, cy: number, r: number, k: string) {
        for (let y = Math.floor(cy - r); y <= Math.ceil(cy + r); y++)
            for (let x = Math.floor(cx - r); x <= Math.ceil(cx + r); x++)
                if ((x - cx) ** 2 + (y - cy) ** 2 <= r * r) this.set(x, y, k);
    }
    text(x: number, y: number, s: string, k: string) {
        for (const ch of s) {
            const g = FONT[ch];
            if (g) g.forEach((row, j) => [...row].forEach((b, i) => b === "1" && this.set(x + i, y + j, k)));
            x += 4;
        }
    }
}

// A wall: base fill, lit left column, shaded right columns, outlined.
function wall(c: Canvas, x: number, y: number, w: number, h: number, base: string, outline = true) {
    c.rect(x, y, w, h, base);
    c.vline(x, y, h, base + "Hi");
    c.rect(x + w - 2, y, 2, h, base + "Sh");
    if (outline) { c.vline(x - 1, y, h, "out"); c.vline(x + w, y, h, "out"); c.hline(x - 1, y - 1, w + 2, "out"); }
}

// A window: frame, glass with a lit corner and a darker bottom row; optional sill/lintel.
function win(c: Canvas, x: number, y: number, w: number, h: number, o: { sill?: string; lintel?: string; cross?: boolean } = {}) {
    c.frame(x, y, w, h, "out");
    c.rect(x + 1, y + 1, w - 2, h - 2, "glass");
    if (h >= 5) c.hline(x + 1, y + h - 2, w - 2, "glassDk");
    c.set(x + 1, y + 1, "glassHi"); c.set(x + 2, y + 1, "glassHi"); c.set(x + 1, y + 2, "glassHi");
    if (o.cross) { c.vline(x + (w >> 1), y + 1, h - 2, "out"); c.hline(x + 1, y + (h >> 1), w - 2, "out"); }
    if (o.sill) c.hline(x - 1, y + h, w + 2, o.sill);
    if (o.lintel) c.hline(x - 1, y - 1, w + 2, o.lintel);
}

// The sidewalk every street-front scene stands on: y 57-63.
function sidewalk(c: Canvas) {
    c.hline(0, 57, W, "walkHi");
    c.rect(0, 58, W, 4, "walk");
    for (let x = 5; x < W; x += 9) c.vline(x, 58, 4, "walkSh");
    c.hline(0, 62, W, "curb");
    c.hline(0, 63, W, "gutter");
}

// A shaded clump: fill, a lit crescent top-left, a shaded crescent bottom-right.
function clump(c: Canvas, cx: number, cy: number, r: number, base: string, hi: string, sh: string) {
    c.disc(cx, cy, r, base);
    for (let y = Math.floor(cy - r); y <= Math.ceil(cy + r); y++)
        for (let x = Math.floor(cx - r); x <= Math.ceil(cx + r); x++) {
            const d = (x - cx) ** 2 + (y - cy) ** 2;
            if (d > r * r) continue;
            if ((x - cx + 1.4) ** 2 + (y - cy + 1.4) ** 2 > r * r) c.set(x, y, hi);
            else if ((x - cx - 1.2) ** 2 + (y - cy - 1.2) ** 2 > r * r) c.set(x, y, sh);
        }
}

// Outline a plant mass's bottom/right edges in its darkest shade.
function edge(c: Canvas, keys: string[], dk: string) {
    const isIn = (x: number, y: number) => keys.includes(c.get(x, y) ?? "");
    const marks: [number, number][] = [];
    for (let y = 0; y < W; y++) for (let x = 0; x < W; x++)
        if (isIn(x, y) && (!isIn(x + 1, y) || !isIn(x, y + 1))) marks.push([x, y]);
    for (const [x, y] of marks) c.set(x, y, dk);
}

const SPARKLE = (c: Canvas, x: number, y: number, big: boolean) => {
    const arm = big ? 2 : 1;
    for (let i = 1; i <= arm; i++) for (const [dx, dy] of [[i, 0], [-i, 0], [0, i], [0, -i]] as const)
        c.set(x + dx, y + dy, i === arm && big ? "#fff3b8" : "#ffe27a");
    c.set(x, y, "#fff4cf");
};

function smoke(c: Canvas, x: number, y: number, h: number, rnd: () => number) {
    const n = Math.max(3, Math.round(h / 4));
    for (let i = n - 1; i >= 0; i--) {
        const t = i / (n - 1);
        const cx = x + t * h * 0.45 + (rnd() - 0.5) * 2;
        const cy = y - t * h;
        const r = 1.6 + t * 3.4;
        const tone = Math.min(SMOKE.length - 2, Math.floor(t * (SMOKE.length - 1)));
        c.disc(cx, cy, r, SMOKE[tone]!);
        // lit upper-left, shaded lower-right
        for (let yy = Math.floor(cy - r); yy <= Math.ceil(cy + r); yy++)
            for (let xx = Math.floor(cx - r); xx <= Math.ceil(cx + r); xx++) {
                if ((xx - cx) ** 2 + (yy - cy) ** 2 > r * r) continue;
                if ((xx - cx + 1) ** 2 + (yy - cy + 1) ** 2 > r * r) c.set(xx, yy, SMOKE[tone + 1]!);
                else if (tone > 0 && (xx - cx - 1) ** 2 + (yy - cy - 1) ** 2 > r * r) c.set(xx, yy, SMOKE[tone - 1]!);
            }
    }
}

function puff(c: Canvas, x: number, y: number, w: number) {
    // a little white cloud, like the house's chimney smoke
    c.hline(x + 1, y, w - 3, CLOUD); c.rect(x, y + 1, w, 2, CLOUD); c.hline(x + 2, y + 3, w - 4, CLOUD);
    c.hline(x + 1, y + 3, 1, CLOUD_SH); c.hline(x + w - 2, y + 2, 2, CLOUD_SH);
}

// ---------- scenes ----------
type Scene = {
    slug: string;
    noun: string;                                  // for titles: "Intact brownstone walk-up"
    pal?: Record<string, Partial<Swatch>>;         // per-scene colour overrides
    draw(c: Canvas, s: State): void;               // in palette keys
    collapse: number;                              // burnt: how deep the roofline caves in (px)
    flames?: number;                               // burnt: chance per window-bottom pixel of a flame
    smoke: [number, number, number][];             // burnt: plumes (x, y, height)
    sparkles: [number, number, boolean][];         // enhanced: (x, y, big)
    after?(c: Canvas, s: State, keys: Canvas, rnd: () => number): void; // literal-colour touches per state
};

function waterTower(c: Canvas, x: number, y: number) {
    // 11 wide, 10 tall: cone roof, banded wooden tank, legs
    c.hline(x + 4, y, 3, "out");
    c.hline(x + 3, y + 1, 5, "slate"); c.set(x + 2, y + 1, "out"); c.set(x + 8, y + 1, "out");
    c.hline(x + 1, y + 2, 9, "slate"); c.set(x, y + 2, "out"); c.set(x + 10, y + 2, "out"); c.set(x + 4, y + 1, "slate3"); c.set(x + 3, y + 2, "slate3");
    c.rect(x + 1, y + 3, 9, 5, "wood"); c.vline(x + 1, y + 3, 5, "woodHi"); c.vline(x + 9, y + 3, 5, "woodSh");
    c.vline(x, y + 3, 5, "out"); c.vline(x + 10, y + 3, 5, "out");
    c.hline(x + 1, y + 4, 9, "out"); c.hline(x + 1, y + 6, 9, "out");
    c.hline(x, y + 8, 11, "out");
    c.vline(x + 2, y + 9, 1, "out"); c.vline(x + 8, y + 9, 1, "out"); c.set(x + 5, y + 9, "out");
}

const walkUp: Scene = {
    slug: "multi-family-walk-up", noun: "brownstone walk-up",
    collapse: 5, smoke: [[30, 14, 13], [46, 18, 10]],
    sparkles: [[6, 6, true], [57, 4, false], [58, 18, true]],
    draw(c) {
        sidewalk(c);
        const L = 10, R = 53;
        wall(c, L, 13, R - L + 1, 44, "brn");
        // cornice with brackets, water tower on the roof
        c.rect(L - 2, 10, R - L + 5, 3, "slate"); c.hline(L - 2, 10, R - L + 5, "slate3"); c.frame(L - 3, 9, R - L + 7, 5, "out");
        for (let x = L + 1; x <= R; x += 5) { c.set(x, 13, "dark"); c.set(x, 14, "dark"); }
        waterTower(c, 39, 0);
        // three upper floors, three bays
        for (const y of [16, 25, 34]) for (const x of [14, 27, 40]) win(c, x, y, 6, 7, { sill: "stone", lintel: "brnDk", cross: true });
        // parlour floor: door bay + two tall windows
        for (const x of [27, 40]) win(c, x, 43, 6, 8, { lintel: "brnDk", cross: true });
        c.rect(13, 42, 8, 9, "out"); c.rect(14, 43, 6, 2, "glass"); c.set(14, 43, "glassHi");
        c.rect(14, 45, 6, 6, "brnDk"); c.vline(16, 45, 6, "out"); c.vline(17, 45, 6, "out"); c.set(15, 48, "gold");
        c.hline(12, 41, 10, "stone");
        // basement windows with bars
        for (const x of [28, 41]) { c.rect(x, 52, 5, 4, "out"); c.rect(x + 1, 53, 3, 2, "glass"); c.set(x + 2, 53, "out"); c.set(x + 2, 54, "out"); }
        // stoop: a landing at the door, three steps down to the left
        c.rect(12, 51, 10, 6, "brn"); c.hline(12, 51, 10, "brnHi");
        for (let k = 0; k < 3; k++) {
            const y = 53 + 2 * k, x = 10 - 2 * k;
            c.rect(x, y, 22 - x, 57 - y, "brn"); c.hline(x, y, 2, "brnHi"); c.vline(x, y + 1, 56 - y, "brnSh"); c.set(x - 1, y, "out"); c.vline(x - 1, y + 1, 56 - y, "out");
        }
        c.vline(11, 51, 2, "out");
        // stoop railing
        c.line(11, 46, 4, 53, "out"); c.vline(4, 53, 4, "out"); c.vline(11, 46, 5, "out");
        for (const [x, y] of [[9, 48], [7, 50], [5, 52]] as const) c.vline(x, y, 52 - y + 2 * Math.floor((11 - x) / 2) - 1, "out");
        // fire escape on the right bay: platforms, railings, stairs, drop ladder
        for (const y of [24, 33, 42]) {
            c.hline(37, y, 13, "out"); c.hline(37, y - 3, 13, "out");
            for (let x = 37; x <= 49; x += 3) c.vline(x, y - 3, 3, "out");
        }
        c.line(47, 24, 40, 32, "out"); c.line(47, 33, 40, 41, "out");
        c.vline(48, 43, 6, "out"); c.vline(50, 43, 6, "out"); for (let y = 44; y < 49; y += 2) c.set(49, y, "out");
    },
    after(c, s, keys) {
        if (s === "enhanced") {
            // flower boxes under the upper windows, a fresh green door
            for (const y of [23, 32]) for (const x of [14, 27]) for (let i = 0; i < 6; i++) c.set(x + i, y, i % 2 ? "#f48fb1" : "#5c9a4c");
            c.rect(14, 45, 6, 6, "#2e7a66"); c.vline(16, 45, 6, "#2b2d42"); c.vline(17, 45, 6, "#2b2d42"); c.set(15, 48, "#ffd35c");
            for (const [x, y] of [[13, 55], [21, 54]] as const) { c.set(x, y, "#5c9a4c"); c.set(x, y - 1, "#f48fb1"); }
        }
    },
};

const tower: Scene = {
    slug: "multi-family-elevator", noun: "apartment tower",
    collapse: 7, smoke: [[30, 6, 6], [40, 16, 12]],
    sparkles: [[8, 8, true], [53, 6, false], [56, 20, true]],
    draw(c) {
        sidewalk(c);
        // side face (depth), shaft, setback, penthouse
        c.rect(46, 18, 4, 39, "limeDk"); c.vline(50, 18, 39, "out"); c.line(46, 17, 49, 17, "out");
        for (let y = 21; y <= 49; y += 4) c.hline(47, y, 2, "slate2");
        wall(c, 16, 15, 30, 42, "lime"); c.vline(46, 18, 39, "limeDk");
        c.hline(15, 14, 32, "stoneSh"); c.hline(14, 14, 1, "out"); c.hline(47, 14, 1, "out");
        wall(c, 21, 6, 20, 8, "lime");
        c.hline(20, 13, 22, "stoneSh");
        c.rect(26, 2, 10, 4, "limeSh"); c.vline(26, 2, 4, "lime"); c.frame(25, 1, 12, 6, "out");
        c.vline(30, 0, 2, "out"); c.set(30, 0, "redSh");
        // window grid
        for (let y = 17; y <= 45; y += 4) for (let x = 19; x <= 42; x += 4) {
            c.set(x, y, "glass"); c.set(x + 1, y, "glassHi"); c.hline(x, y + 1, 2, "glassDk");
        }
        for (const y of [8, 11]) for (let x = 23; x <= 38; x += 4) { c.set(x, y, "glass"); c.set(x + 1, y, "glassHi"); c.hline(x, y + 1, 2, "glassDk"); }
        // a few window AC units
        for (const [x, y] of [[23, 23], [35, 31], [27, 39], [39, 19]] as const) c.hline(x, y + 2, 2, "steel");
        // lobby: green canopy on brass poles, glass doors, lobby windows
        c.hline(16, 48, 30, "stoneSh");
        c.rect(18, 50, 7, 6, "out"); c.rect(19, 51, 5, 4, "glass"); c.set(19, 51, "glassHi");
        c.rect(37, 50, 7, 6, "out"); c.rect(38, 51, 5, 4, "glass"); c.set(38, 51, "glassHi");
        c.rect(27, 51, 8, 6, "out"); c.rect(28, 52, 6, 5, "glass"); c.vline(31, 52, 5, "out"); c.set(28, 52, "glassHi");
        c.rect(25, 47, 12, 3, "awG"); c.hline(25, 49, 12, "awGSh"); c.hline(25, 46, 12, "out"); c.vline(24, 46, 4, "out"); c.vline(37, 46, 4, "out");
        c.vline(25, 50, 7, "gold"); c.vline(36, 50, 7, "gold");
        // planters
        for (const x of [17, 42]) { c.rect(x, 55, 3, 2, "slate"); c.hline(x, 54, 3, "leaf"); c.set(x + 1, 53, "leafHi"); }
    },
    after(c, s) {
        if (s === "enhanced") {
            // gold trim on the canopy, a lit crown
            c.hline(25, 49, 12, "#f0c048");
            for (let x = 22; x <= 40; x += 3) c.set(x, 5, "#ffd35c");
            c.set(30, 0, "#fbbf24");
        }
    },
};

const corner: Scene = {
    slug: "mixed-residential-commercial", noun: "corner bodega with apartments",
    collapse: 5, smoke: [[22, 14, 12], [50, 18, 10]],
    sparkles: [[3, 8, true], [60, 6, true], [33, 4, false]],
    draw(c, s) {
        sidewalk(c);
        // side facade (receding, in shade), front facade
        c.rect(42, 17, 14, 40, "ochSh"); c.vline(56, 18, 39, "out"); c.line(42, 15, 56, 17, "out");
        c.line(42, 16, 55, 18, "ochDk");
        wall(c, 6, 16, 36, 41, "och");
        c.vline(42, 16, 41, "ochDk");
        // cornice
        c.rect(5, 13, 38, 3, "slate"); c.hline(5, 13, 38, "slate3"); c.frame(4, 12, 40, 5, "out");
        for (let x = 7; x < 42; x += 4) c.set(x, 17, "dark");
        // apartments: two floors
        for (const y of [20, 29]) {
            for (const x of [9, 18, 27, 35]) win(c, x, y, 5, 7, { sill: "stone", cross: true });
            for (const x of [45, 51]) win(c, x, y + 1, 3, 6, { sill: "stoneSh" });
        }
        // sign band
        c.rect(6, 37, 36, 5, "awG"); c.hline(6, 37, 36, "awGSh"); c.text(10, 37, "DELI", "gold");
        c.text(28, 37, "24H", "cream");
        // storefront under the awning
        c.rect(6, 46, 36, 11, "ochDk");
        c.rect(8, 47, 13, 8, "out"); c.rect(9, 48, 11, 6, "glass");
        c.rect(30, 47, 11, 8, "out"); c.rect(31, 48, 9, 6, "glass");
        c.rect(23, 46, 6, 11, "out"); c.rect(24, 47, 4, 9, "glass"); c.set(27, 52, "gold");
        // goods on the shelves
        const goods = ["red", "gold", "signB", "leafHi", "awR", "cream"];
        for (const [x0, w] of [[9, 11], [31, 9]] as const) for (const y of [50, 52]) for (let i = 0; i < w; i += 2) c.set(x0 + i, y, goods[(i + y) % goods.length]!);
        c.rect(44, 47, 11, 7, "out"); c.rect(45, 48, 9, 5, "glass"); c.set(45, 48, "glassHi");
        c.rect(42, 54, 14, 3, "ochDk");
        // awning (burnt: ripped to tatters)
        for (let x = 5; x <= 42; x++) {
            if (s === "burnt" && [7, 8, 13, 19, 20, 21, 27, 33, 34, 39].includes(x)) { c.set(x, 42, "awRSh"); continue; }
            const stripe = Math.floor((x - 5) / 3) % 2 ? "cream" : "awR";
            c.vline(x, 42, 3, stripe); c.set(x, 42, stripe === "awR" ? "awRSh" : "stoneSh");
            if (x % 2) c.set(x, 45, stripe);
        }
        for (let x = 43; x <= 56; x++) {
            if (s === "burnt" && [45, 46, 50, 54].includes(x)) continue;
            const stripe = Math.floor((x - 43) / 3) % 2 ? "stoneSh" : "awRSh";
            c.vline(x, 42, 3, stripe); if (x % 2) c.set(x, 45, stripe);
        }
        // fruit crates on the sidewalk
        for (const [x, fruit] of [[9, "red"], [13, "gold"], [17, "leafHi"]] as const) {
            c.rect(x, 54, 4, 3, "wood"); c.hline(x, 55, 4, "woodSh"); c.frame(x, 54, 4, 3, "woodSh");
            c.hline(x, 53, 4, fruit); c.set(x + 1, 52, fruit);
        }
    },
    after(c, s) {
        if (s === "enhanced") {
            // flower boxes, a lit OPEN sign in the door
            for (const y of [27, 36]) for (const x of [9, 18, 27, 35]) for (let i = 0; i < 5; i++) c.set(x + i, y, i % 2 ? "#f48fb1" : "#5c9a4c");
            c.hline(24, 48, 4, "#ef8f95"); c.hline(24, 49, 4, "#f48fb1");
        }
    },
};

const office: Scene = {
    slug: "commercial-office", noun: "glass office tower",
    collapse: 6, flames: 0.12, smoke: [[24, 6, 6], [30, 24, 14], [52, 36, 10]],
    sparkles: [[5, 10, true], [58, 12, true], [50, 26, false]],
    draw(c) {
        sidewalk(c);
        // tower: glass curtain wall, mullions, a diagonal reflection
        const L = 9, R = 35, T = 7;
        for (let y = T; y <= 47; y++) for (let x = L; x <= R; x++) {
            const d = (x + y) % 26;
            c.set(x, y, d < 3 || d === 5 ? "ogHi" : x > R - 3 ? "ogSh" : "og");
        }
        for (let x = L + 3; x <= R; x += 4) c.vline(x, T, 41, "ogDk");
        for (let y = T + 3; y <= 47; y += 4) c.hline(L, y, R - L + 1, "ogDk");
        // side face
        for (let y = T + 2; y <= 56; y++) c.hline(R + 1, y, 5, "ogSh");
        for (let y = T + 5; y <= 56; y += 4) c.hline(R + 1, y, 5, "ogDk");
        c.line(R + 1, T, R + 5, T + 2, "out"); c.vline(R + 6, T + 2, 55 - T, "out");
        c.vline(L - 1, T, 50, "out"); c.hline(L - 1, T - 1, R - L + 3, "out");
        // crown and spire
        c.rect(13, 3, 19, 3, "slate3"); c.hline(13, 5, 19, "slate2"); c.frame(12, 2, 21, 5, "out");
        c.rect(19, 0, 7, 2, "slate3"); c.vline(18, 0, 2, "out"); c.vline(26, 0, 2, "out");
        // lobby: stone base, glass, a revolving door, steel canopy
        c.rect(L, 48, R - L + 1, 9, "stoneSh"); c.hline(L, 48, R - L + 1, "stone");
        c.rect(11, 50, 7, 7, "out"); c.rect(12, 51, 5, 6, "glass"); c.set(12, 51, "glassHi");
        c.rect(27, 50, 7, 7, "out"); c.rect(28, 51, 5, 6, "glass"); c.set(28, 51, "glassHi");
        c.rect(19, 51, 7, 6, "out"); c.rect(20, 52, 5, 5, "glass"); c.vline(22, 52, 5, "out"); c.set(20, 52, "glassHi");
        c.hline(17, 49, 11, "steelHi"); c.hline(17, 50, 11, "steelSh");
        // low stone annex with glass storefronts
        wall(c, 43, 34, 17, 23, "lime");
        c.rect(42, 31, 19, 3, "slate"); c.hline(42, 31, 19, "slate3"); c.frame(41, 30, 21, 5, "out");
        for (const x of [45, 51]) win(c, x, 37, 5, 5, { sill: "limeSh" });
        c.rect(44, 46, 15, 3, "signB"); c.hline(44, 48, 15, "signBSh"); c.hline(43, 45, 17, "out");
        c.rect(44, 49, 15, 8, "out"); c.rect(45, 50, 6, 6, "glass"); c.rect(52, 50, 6, 7, "glass"); c.set(45, 50, "glassHi"); c.set(52, 50, "glassHi");
    },
    after(c, s, keys, rnd) {
        if (s === "enhanced") {
            // some offices lit, the crown lit gold
            for (let y = 7; y <= 44; y += 4) for (let x = 9; x <= 32; x += 4) if (rnd() < 0.35) c.rect(x, y, 3, 3, (x + y) % 3 ? "#ffd98a" : "#fff0b3");
            c.hline(13, 5, 19, "#f0c048"); for (let x = 14; x < 32; x += 3) c.set(x, 3, "#fff4cf");
            c.hline(19, 0, 7, "#ffd35c");
        }
    },
};

const factory: Scene = {
    slug: "industrial-manufacturing", noun: "factory",
    collapse: 6, smoke: [[16, 22, 14], [53, 4, 6], [38, 20, 10]],
    sparkles: [[7, 6, true], [30, 10, false], [61, 18, true]],
    draw(c, s) {
        sidewalk(c);
        // smokestack: banded brick
        c.rect(50, 6, 6, 51, "red"); c.vline(50, 6, 51, "redHi"); c.vline(55, 6, 51, "redSh");
        for (let y = 13; y < 56; y += 4) for (let x = 50 + (y % 8 ? 0 : 2); x < 55; x += 4) c.set(x, y, "redDk");
        c.rect(50, 9, 6, 2, "cream"); c.vline(55, 9, 2, "stoneSh");
        c.rect(49, 4, 8, 2, "dark"); c.frame(48, 3, 10, 4, "out");
        c.vline(49, 7, 50, "out"); c.vline(56, 7, 50, "out");
        if (s !== "burnt") puff(c, 44, 0, 10);
        // hall: ribbed corrugated walls under a sawtooth roof
        wall(c, 4, 27, 44, 30, "cor");
        for (let x = 7; x < 46; x += 4) c.vline(x, 27, 30, "corSh");
        for (let k = 0; k < 4; k++) {
            const x0 = 4 + 11 * k;
            for (let i = 0; i <= 10; i++) {
                const top = 18 + Math.round(i * 0.8);
                c.vline(x0 + i, top, 26 - top, i < 2 ? "glass" : i < 4 ? "slate3" : "slate2");
                c.set(x0 + i, top - 1, "out");
            }
            c.set(x0 + 1, 19, "glassHi"); c.set(x0, 19, "glassHi");
            c.vline(x0 - 1, 17, 10, "out");
        }
        c.vline(48, 17, 10, "out"); c.hline(3, 26, 46, "out");
        // high strip windows
        for (const x of [7, 20, 33]) { c.rect(x, 29, 11, 6, "out"); for (let i = 0; i < 3; i++) c.rect(x + 1 + i * 3 + (i > 0 ? 0 : 0), 30, 3, 4, "glass"); c.set(x + 4, 30, "out"); c.set(x + 7, 30, "out"); c.vline(x + 4, 30, 4, "out"); c.vline(x + 7, 30, 4, "out"); c.set(x + 1, 30, "glassHi"); }
        // loading dock: two roll-up doors (one half open), bumpers, hazard edge
        for (const [x, open] of [[8, false], [26, true]] as const) {
            c.rect(x, 38, 14, 15, "out");
            c.rect(x + 1, 39, 12, 14, "steelHi");
            for (let y = 40; y < 53; y += 2) c.hline(x + 1, y, 12, "steel");
            if (open) { c.rect(x + 1, 46, 12, 7, "dark"); c.hline(x + 1, 46, 12, "steelSh"); c.rect(x + 3, 49, 4, 4, "wood"); c.hline(x + 3, 49, 4, "woodHi"); }
        }
        c.rect(4, 53, 44, 4, "stoneSh"); c.hline(4, 53, 44, "stone");
        for (let x = 4; x < 48; x++) c.set(x, 54, Math.floor(x / 2) % 2 ? "gold" : "out");
        for (const x of [9, 20, 27, 38]) c.rect(x, 53, 2, 3, "dark");
        c.vline(3, 53, 4, "out"); c.vline(48, 27, 30, "out");
        // pipe to the stack
        c.hline(48, 33, 2, "steel"); c.hline(48, 34, 2, "steelSh");
    },
    after(c, s) {
        if (s === "enhanced") {
            // fresh hazard stripes, a lit sign
            for (let x = 4; x < 48; x++) c.set(x, 54, Math.floor(x / 2) % 2 ? "#ffd35c" : "#2b2d42");
            c.rect(41, 38, 5, 4, "#2b2d42"); c.rect(42, 39, 3, 2, "#5c9a4c");
        }
    },
};

const transit: Scene = {
    slug: "transportation-utility", noun: "elevated train and substation",
    collapse: 4, flames: 0.5, smoke: [[16, 12, 12], [44, 14, 12], [42, 40, 8]],
    sparkles: [[6, 4, true], [32, 3, false], [58, 6, true]],
    draw(c) {
        sidewalk(c);
        // train: two silver cars with a magenta stripe
        for (const [x0, w] of [[2, 29], [33, 29]] as const) {
            c.rect(x0, 12, w, 9, "sil"); c.hline(x0, 12, w, "silHi"); c.hline(x0, 19, w, "purple"); c.hline(x0, 20, w, "silSh");
            c.frame(x0 - 1, 11, w + 2, 11, "out"); c.set(x0 - 1, 11, null); c.set(x0 + w, 11, null);
            for (let x = x0 + 2; x < x0 + w - 3; x += 5) {
                if ((x - x0) % 15 === 7) { c.rect(x, 13, 3, 7, "silSh"); c.rect(x + 1, 14, 1, 3, "glass"); continue; }
                c.rect(x, 14, 3, 3, "glass"); c.set(x, 14, "glassHi"); c.hline(x, 17, 3, "silSh");
            }
            c.rect(x0 + 2, 21, 4, 2, "dark"); c.rect(x0 + w - 6, 21, 4, 2, "dark");
        }
        c.hline(31, 17, 2, "out");
        c.rect(2, 13, 2, 3, "lamp"); // headlight
        // rails, then the deck girder: flanges with an open lattice
        c.hline(0, 23, W, "steelHi"); c.hline(0, 24, W, "trunkSh");
        c.hline(0, 25, W, "elHi"); c.hline(0, 26, W, "el"); c.hline(0, 31, W, "elSh"); c.hline(0, 32, W, "out");
        for (let x = 0; x < W; x++) for (let y = 27; y <= 30; y++) {
            const m = (x + y) % 8, n = (x - y + 64) % 8;
            if (m === 0 || n === 0) c.set(x, y, "el");
            if (x % 16 === 0) c.set(x, y, "elSh");
        }
        // columns with knee braces
        for (const x of [6, 29, 52]) {
            c.rect(x, 33, 4, 22, "el"); c.vline(x, 33, 22, "elHi"); c.vline(x + 3, 33, 22, "elSh");
            c.vline(x - 1, 33, 22, "out"); c.vline(x + 4, 33, 22, "out");
            c.line(x - 1, 37, x - 4, 33, "el"); c.line(x + 4, 37, x + 7, 33, "el");
            c.rect(x - 2, 55, 8, 2, "elSh"); c.hline(x - 2, 54, 8, "out");
        }
        // subway entrance: railing and green globe lamps
        c.rect(14, 51, 12, 6, "out"); c.rect(15, 52, 10, 4, "slate"); c.hline(15, 53, 10, "slate2");
        for (const x of [14, 25]) { c.vline(x, 47, 4, "out"); c.rect(x - 1, 44, 3, 3, "globe"); c.hline(x - 1, 43, 3, "out"); c.set(x - 1, 44, "lampHi"); }
        // substation: transformer with fins, insulators, a high-voltage sign
        c.rect(36, 44, 13, 13, "steel"); c.vline(36, 44, 13, "steelHi"); c.vline(48, 44, 13, "steelSh");
        for (let x = 38; x < 48; x += 2) c.vline(x, 45, 11, "steelSh");
        c.frame(35, 43, 15, 14, "out");
        for (const x of [38, 42, 46]) { c.vline(x, 38, 5, "cream"); c.set(x, 39, "out"); c.set(x, 41, "out"); c.set(x, 37, "out"); }
        c.rect(39, 46, 7, 7, "gold"); c.frame(39, 46, 7, 7, "out");
        for (const [x, y] of [[43, 47], [42, 48], [41, 49], [42, 49], [43, 49], [42, 50], [41, 51]] as const) c.set(x, y, "out");
    },
    after(c, s) {
        if (s === "enhanced") {
            for (let x = 4; x < 62; x += 6) c.set(x, 32, "#ffd35c");
        }
    },
};

const library: Scene = {
    slug: "public-facilities", noun: "public library",
    collapse: 5, smoke: [[24, 14, 12], [40, 20, 12]],
    sparkles: [[6, 6, true], [57, 8, true], [50, 2, false]],
    draw(c) {
        sidewalk(c);
        // flag on the apex
        c.vline(31, 1, 12, "steelHi"); c.set(31, 0, "gold");
        for (let y = 1; y <= 7; y++) c.hline(32, y, 10, y % 2 ? "red" : "stone");
        c.rect(32, 1, 5, 4, "flagB"); c.set(33, 2, "stone"); c.set(35, 2, "stone"); c.set(34, 3, "stone");
        // pediment
        for (let y = 13; y <= 21; y++) {
            const half = Math.round((y - 12) * 2.9);
            c.hline(31 - half, y, 2 * half + 2, "stone");
            c.set(31 - half - 1, y, "out"); c.set(32 + half + 1, y, "out");
            if (y > 14 && y < 21) c.hline(31 - half + 3, y, Math.max(0, 2 * half - 4), "stoneSh");
        }
        c.hline(30, 12, 4, "out"); c.disc(31.5, 17.5, 2.2, "gold"); c.set(31, 16, "cream");
        // cornice, frieze with lettering, architrave
        c.hline(4, 22, 56, "cream"); c.hline(4, 23, 56, "stoneSh"); c.vline(3, 22, 2, "out"); c.vline(60, 22, 2, "out");
        c.rect(6, 24, 52, 6, "stone"); c.vline(6, 24, 6, "cream"); c.text(18, 24, "LIBRARY", "slate");
        c.hline(6, 29, 52, "stoneSh"); c.vline(5, 24, 6, "out"); c.vline(58, 24, 6, "out");
        // wings and the shaded portico wall
        wall(c, 7, 30, 6, 21, "lime", false); wall(c, 51, 30, 6, 21, "lime", false);
        c.vline(6, 30, 21, "out"); c.vline(57, 30, 21, "out");
        for (const x of [8, 52]) win(c, x, 33, 4, 12, { sill: "limeSh", cross: true });
        c.rect(13, 30, 38, 21, "stoneDk");
        c.rect(27, 37, 10, 14, "out"); c.rect(28, 38, 8, 13, "wood"); c.vline(31, 38, 13, "woodSh"); c.vline(32, 38, 13, "woodSh"); c.rect(28, 38, 8, 3, "glass"); c.set(28, 38, "glassHi");
        for (const x of [18, 41]) win(c, x, 36, 5, 8, { cross: true });
        // columns
        for (const x of [13, 21, 38, 46]) {
            c.rect(x, 32, 5, 17, "stone"); c.vline(x, 32, 17, "cream"); c.vline(x + 3, 32, 17, "stoneSh"); c.vline(x + 4, 32, 17, "stoneDk");
            c.vline(x + 2, 33, 15, "stoneSh");
            c.rect(x - 1, 30, 7, 2, "cream"); c.hline(x - 1, 31, 7, "stoneSh");
            c.rect(x - 1, 49, 7, 2, "stone"); c.hline(x - 1, 50, 7, "stoneSh");
        }
        // steps
        for (const [y, x0, x1] of [[51, 7, 56], [53, 5, 58], [55, 3, 60]] as const) {
            c.hline(x0, y, x1 - x0 + 1, "cream"); c.hline(x0, y + 1, x1 - x0 + 1, "stoneSh");
            c.vline(x0 - 1, y, 2, "out"); c.vline(x1 + 1, y, 2, "out");
        }
        // lamps
        for (const x of [1, 62]) { c.vline(x, 45, 12, "out"); c.rect(x - 1, 42, 3, 3, "lamp"); c.set(x - 1, 42, "lampHi"); c.hline(x - 1, 41, 3, "out"); }
    },
    after(c, s) {
        if (s === "enhanced") {
            c.text(18, 24, "LIBRARY", "#b8862c");
            for (const x of [14, 22, 39, 47]) { c.set(x, 49, "#f48fb1"); c.set(x + 2, 49, "#5c9a4c"); }
        }
    },
};

function tree(c: Canvas, s: State, x: number, top: number, base: number, r: number, rnd: () => number) {
    // trunk
    c.rect(x - 1, top, 3, base - top + 1, "trunk"); c.vline(x + 1, top, base - top + 1, "trunkSh");
    c.hline(x - 2, base, 5, "trunkSh");
    if (s === "burnt") {
        // bare, charred branches
        const tips: [number, number][] = [[x - r, top - r + 2], [x - r + 3, top - r - 3], [x, top - r - 5], [x + r - 3, top - r - 2], [x + r, top - r + 3]];
        for (const [tx, ty] of tips) {
            c.line(x, top + 2, tx, ty, "trunkSh");
            c.line(tx, ty, tx + (tx < x ? -2 : 2), ty - 2, "trunkSh");
        }
        return;
    }
    const cy = top - r + 3;
    const blobs: [number, number, number][] = [[x, cy, r], [x - r * 0.6, cy + r * 0.35, r * 0.65], [x + r * 0.6, cy + r * 0.35, r * 0.65], [x, cy - r * 0.45, r * 0.6]];
    for (const [bx, by, br] of blobs) clump(c, bx, by, br, "leaf", "leafHi", "leafSh");
    for (let i = 0; i < r * 1.6; i++) {
        const a = rnd() * Math.PI * 2, d = rnd() * r * 0.7;
        clump(c, x + Math.cos(a) * d, cy + Math.sin(a) * d, 2.2, "leaf", "leafHi", "leafSh");
    }
}

const park: Scene = {
    slug: "open-space-recreation", noun: "park",
    collapse: 0, smoke: [[16, 22, 14], [48, 24, 12]],
    sparkles: [[30, 8, true], [4, 4, false], [60, 4, true]],
    draw(c, s) {
        const rnd = rng(7);
        sidewalk(c);
        // lawn with a gravel path
        c.rect(0, 40, W, 17, "grass"); c.hline(0, 40, W, "grassSh");
        for (let i = 0; i < 40; i++) { const x = Math.floor(rnd() * W), y = 41 + Math.floor(rnd() * 15); c.set(x, y, "grassSh"); c.set(x + 1, y - 1, "grassSh"); }
        for (let y = 41; y <= 56; y++) {
            const t = (y - 41) / 15, cx = 33 + t * 8 + Math.sin(t * 3) * 2, hw = 1 + t * 4;
            c.hline(Math.round(cx - hw), y, Math.round(2 * hw) + 1, "gravel");
            c.set(Math.round(cx - hw) - 1, y, "gravelSh"); c.set(Math.round(cx + hw) + 1, y, "gravelSh");
        }
        // trees
        tree(c, s, 14, 26, 46, 11, rnd);
        tree(c, s, 50, 29, 44, 8, rnd);
        if (s !== "burnt") edge(c, ["leaf", "leafHi", "leafSh"], "leafDk");
        // flower bed
        for (let x = 3; x < 10; x++) { c.set(x, 52, "leafSh"); if (x % 2) c.set(x, 51, x % 4 === 1 ? "red" : "gold"); }
        // bench: two back slats, a seat, iron ends
        c.hline(20, 45, 13, "wood"); c.hline(20, 47, 13, "wood"); c.hline(20, 46, 13, "woodSh");
        c.hline(20, 49, 13, "woodHi"); c.hline(20, 50, 13, "woodSh");
        c.vline(19, 44, 9, "out"); c.vline(33, 44, 9, "out"); c.vline(21, 51, 2, "out"); c.vline(31, 51, 2, "out");
        // lamp post
        c.vline(43, 32, 22, "out"); c.hline(42, 54, 3, "out");
        c.hline(41, 27, 5, "out"); c.rect(41, 28, 5, 3, "lamp"); c.set(41, 28, "lampHi"); c.vline(41, 28, 3, "out"); c.vline(45, 28, 3, "out"); c.hline(42, 31, 3, "out"); c.set(43, 26, "out");
        // hoop fence along the sidewalk
        for (let x = 0; x < W; x++) if (x < 34 || x > 46) {
            const p = x % 6;
            c.set(x, p === 0 ? 56 : p === 1 || p === 5 ? 55 : 54, "out");
        }
    },
    after(c, s, keys, rnd) {
        if (s === "enhanced") {
            // mowed stripes, blossoms, more flowers, a brighter lamp
            for (let y = 41; y <= 56; y++) for (let x = 0; x < W; x++) if (keys.get(x, y) === "grass" && Math.floor(x / 4) % 2) c.set(x, y, "#5f9150");
            for (let i = 0; i < 70; i++) {
                const x = Math.floor(rnd() * W), y = Math.floor(rnd() * 40);
                if (["leaf", "leafHi"].includes(keys.get(x, y) ?? "")) c.set(x, y, i % 3 ? "#f48fb1" : "#ffffff");
            }
            for (let x = 2; x < 16; x++) if (keys.get(x, 52) && x % 2 === 0) { c.set(x, 51, x % 4 ? "#f48fb1" : "#ffd35c"); c.set(x, 52, "#467a45"); }
            c.set(40, 29, "#fff4cf"); c.set(46, 29, "#fff4cf");
        }
    },
};

function car(c: Canvas, s: State, x: number, body: string, shade: string, taxi = false) {
    // front view, 13 wide: roof, windshield, hood, lights, bumper, wheels
    const wreck = s === "burnt";
    const y = wreck ? 1 : 0; // a wreck sits on its rims
    c.rect(x + 2, 41 + y, 9, 2, body); c.hline(x + 2, 40 + y, 9, "out");
    c.rect(x + 1, 43 + y, 11, 4, "glass"); c.vline(x + 1, 43 + y, 4, body); c.vline(x + 11, 43 + y, 4, body);
    c.set(x + 3, 43 + y, "glassHi"); c.set(x + 4, 43 + y, "glassHi"); c.set(x + 3, 44 + y, "glassHi");
    c.vline(x, 42 + y, 6, "out"); c.vline(x + 12, 42 + y, 6, "out"); c.set(x + 1, 41 + y, "out"); c.set(x + 11, 41 + y, "out");
    c.rect(x, 47 + y, 13, 4, body); c.hline(x, 50 + y, 13, shade);
    c.rect(x + 1, 48 + y, 2, 2, "lamp"); c.rect(x + 10, 48 + y, 2, 2, "lamp"); c.rect(x + 4, 48 + y, 5, 2, "dark");
    c.hline(x, 51 + y, 13, "steelHi"); c.vline(x - 1, 46 + y, 6, "out"); c.vline(x + 13, 46 + y, 6, "out");
    c.set(x - 1, 45 + y, "out"); c.set(x + 13, 45 + y, "out");
    if (!wreck) { c.rect(x + 1, 52, 3, 3, "tire"); c.rect(x + 9, 52, 3, 3, "tire"); }
    else { c.hline(x + 1, 53, 3, "steelDk"); c.hline(x + 9, 53, 3, "steelDk"); }
    if (taxi) { c.rect(x + 4, 38 + y, 5, 2, "cream"); c.hline(x + 4, 38 + y, 5, "out"); c.set(x + 3, 39 + y, "out"); c.set(x + 9, 39 + y, "out"); }
}

const parking: Scene = {
    slug: "parking", noun: "parking lot",
    collapse: 0, flames: 0.6, smoke: [[9, 36, 16], [54, 36, 14], [24, 40, 8]],
    sparkles: [[6, 8, true], [56, 24, true], [24, 14, false]],
    draw(c, s) {
        sidewalk(c);
        // lot: asphalt, a back curb, stall lines
        c.rect(0, 36, W, 21, "asph"); c.hline(0, 35, W, "curb"); c.hline(0, 34, W, "walk");
        const rnd = rng(11);
        for (let i = 0; i < 30; i++) c.set(Math.floor(rnd() * W), 37 + Math.floor(rnd() * 19), "asphHi");
        for (const x of [1, 16, 31, 46, 61]) c.vline(x, 38, 18, "paint");
        c.hline(0, 56, W, "paint");
        // attendant's booth with a gate arm
        c.rect(3, 23, 10, 11, "cream"); c.vline(12, 23, 11, "stoneSh"); c.frame(2, 22, 12, 13, "out");
        c.rect(1, 20, 14, 2, "awR"); c.hline(1, 20, 14, "awRSh"); c.frame(0, 19, 16, 4, "out");
        c.rect(4, 25, 7, 4, "out"); c.rect(5, 26, 5, 2, "glass"); c.set(5, 26, "glassHi");
        for (let x = 16; x < 30; x++) c.set(x, 30, Math.floor(x / 2) % 2 ? "awR" : "stone");
        c.hline(16, 29, 14, "out"); c.hline(16, 31, 14, "out"); c.vline(14, 28, 6, "out");
        // the P sign
        c.vline(46, 16, 18, "steel"); c.vline(47, 16, 18, "steelSh");
        c.rect(39, 1, 16, 15, "signB"); c.hline(39, 14, 16, "signBSh"); c.frame(38, 0, 18, 17, "out"); c.frame(40, 2, 14, 12, "stone");
        c.rect(44, 4, 2, 9, "stone"); c.rect(46, 4, 3, 2, "stone"); c.rect(46, 8, 3, 2, "stone"); c.rect(48, 5, 2, 4, "stone"); c.set(48, 4, "signB"); c.set(48, 9, "signB");
        // cars: a cab, a red sedan, a blue one; stall 3 is empty
        car(c, s, 2, "taxi", "taxiSh", true);
        car(c, s, 17, "red", "redSh");
        car(c, s, 47, "carB", "carBSh");
        c.rect(36, 50, 4, 2, "asphHi");
    },
    after(c, s, keys, rnd) {
        if (s === "enhanced") {
            // EV charger in the empty stall, wheel stops, planters
            c.rect(37, 44, 4, 8, "#2b2d42"); c.rect(38, 45, 2, 3, "#5c9a4c"); c.set(38, 46, "#fff4cf"); c.line(40, 49, 43, 52, "#2b2d42");
            for (const x of [5, 20, 35, 50]) c.hline(x, 55, 6, "#ffd35c");
            for (const x of [20, 34]) { c.rect(x, 32, 3, 2, "#8a5a3c"); c.hline(x, 31, 3, "#5c9a4c"); c.set(x + 1, 30, "#f48fb1"); }
        }
        if (s === "burnt") {
            // scorch marks under the wrecks
            for (let i = 0; i < 60; i++) {
                const x = Math.floor(rnd() * W), y = 46 + Math.floor(rnd() * 10);
                if (keys.get(x, y) === "asph") c.set(x, y, "#141217");
            }
        }
    },
};

const vacant: Scene = {
    slug: "vacant-land", noun: "vacant lot",
    pal: {
        dirt: { en: "#7a9c6e" }, dirtHi: { en: "#88b66c" }, dirtSh: { en: "#5f9150" },
        steel: { en: "#b8bcc4" }, steelHi: { en: "#d8dbe0" }, steelSh: { en: "#8d9099" },
    },
    collapse: 0, smoke: [[52, 46, 18], [12, 48, 10]],
    sparkles: [[8, 10, true], [56, 12, true], [30, 16, false]],
    draw(c, s) {
        const rnd = rng(5);
        sidewalk(c);
        // the lot: packed dirt with pebbles
        c.rect(0, 38, W, 19, "dirt"); c.hline(0, 38, W, "dirtSh");
        for (let i = 0; i < 70; i++) c.set(Math.floor(rnd() * W), 39 + Math.floor(rnd() * 18), i % 2 ? "dirtHi" : "dirtSh");
        if (s !== "enhanced") {
            // rubble mound (broken bricks and concrete) and an old tire
            for (let y = 45; y <= 56; y++) {
                const hw = Math.min(9, (y - 45) * 1.1 + 1.5);
                c.hline(Math.round(51 - hw), y, Math.round(2 * hw) + 1, y < 48 ? "stoneDk" : "steelSh");
                c.set(Math.round(51 + hw), y, "out");
            }
            for (let i = 0; i < 16; i++) {
                const y = 47 + Math.floor(rnd() * 9), hw = Math.min(8, (y - 45) * 1.1);
                const x = Math.round(51 - hw + rnd() * (2 * hw - 2));
                const k = i % 3 === 2 ? "stoneSh" : "red";
                c.hline(x, y, 2, k); c.hline(x, y + 1, 2, k === "red" ? "redDk" : "stoneDk");
            }
            c.disc(11, 52, 3.4, "tire"); c.disc(11, 52, 1.4, "dirtSh"); c.set(9, 50, "slate2"); c.set(10, 49, "slate2");
        } else {
            // landscaped: gravel path, shrubs, saplings
            for (let x = 0; x < W; x++) c.set(x, 47, "gravel"), c.set(x, 48, "gravelSh");
            for (const x of [10, 52]) { c.rect(x, 30, 2, 17, "trunk"); c.vline(x + 1, 30, 17, "trunkSh"); clump(c, x + 0.5, 25, 6, "leaf", "leafHi", "leafSh"); clump(c, x - 2, 28, 3.5, "leaf", "leafHi", "leafSh"); clump(c, x + 3, 28, 3.5, "leaf", "leafHi", "leafSh"); }
        }
        // chain-link fence: posts, top rail, diamond mesh
        for (let y = 29; y <= 55; y++) for (let x = 3; x <= 60; x++) if ((x + y) % 6 === 0 || (x - y + 120) % 6 === 0) c.set(x, y, "steel");
        c.hline(2, 28, 60, "steelHi"); c.hline(2, 29, 60, "steelSh");
        for (const x of [2, 21, 42, 61]) { c.vline(x, 27, 30, "steelHi"); c.set(x, 26, "out"); c.vline(x + (x === 61 ? 0 : 1), 29, 27, "steelSh"); }
        // barbed wire
        for (let x = 2; x < 62; x++) c.set(x, 25 + ((x % 4) === 0 ? 0 : (x % 2)), "steelSh");
        // the sign
        c.rect(23, 33, 18, 15, "cream"); c.frame(22, 32, 20, 17, "awR"); c.frame(21, 31, 22, 19, "out");
        c.text(27, 35, "FOR", "awR"); c.text(25, 41, "SALE", "awR");
        // weeds through the fence
        if (s !== "enhanced") for (const [x, h] of [[4, 7], [7, 4], [16, 6], [19, 3], [30, 5], [35, 8], [38, 4], [45, 6], [58, 7], [61, 4]] as const) {
            c.vline(x, 57 - h, h, "leaf"); c.set(x, 57 - h, "leafHi");
            c.line(x - 1, 56, x - 3, 57 - Math.ceil(h * 0.6), "leafSh"); c.line(x + 1, 56, x + 3, 57 - Math.ceil(h * 0.7), "leafHi");
        }
        else for (let x = 1; x < W; x += 3) { c.set(x, 56, "leaf"); c.set(x + 1, 55, "leafHi"); if (x % 2) c.set(x, 55, "red"); }
    },
};

const SCENES = [walkUp, tower, corner, office, factory, transit, library, park, parking, vacant];

// ---------- states ----------
function rng(seed: number) {
    return () => {
        seed = (seed + 0x6d2b79f5) | 0;
        let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
}
const hash = (s: string) => [...s].reduce((h, ch) => Math.imul(h ^ ch.charCodeAt(0), 16777619), 2166136261) >>> 0;

function burn(c: Canvas, keys: Canvas, scene: Scene, rnd: () => number) {
    const kind = (x: number, y: number) => { const k = keys.get(x, y); return k === null ? null : kindOf(k); };
    const subject = (x: number, y: number) => { const k = kind(x, y); return k !== null && k !== "ground" && k !== "fx"; };
    // soot streaks above windows, flames along their bottoms
    for (let y = 0; y < W; y++) for (let x = 0; x < W; x++) {
        if (kind(x, y) !== "glass") continue;
        if (kind(x, y - 1) !== "glass") for (let d = 1; d <= 3; d++)
            if (subject(x, y - d) && kind(x, y - d) !== "glass" && rnd() < [0.85, 0.55, 0.25][d - 1]!) c.set(x, y - d, SOOT[d - 1]!);
        if (kind(x, y + 1) !== "glass" && rnd() < (scene.flames ?? 0.25)) {
            c.set(x, y, FLAME[Math.floor(rnd() * 3)]!);
            if (kind(x, y - 1) === "glass" && rnd() < 0.5) c.set(x, y - 1, "#dc2626");
        }
    }
    // char noise
    for (let y = 0; y < W; y++) for (let x = 0; x < W; x++) if (subject(x, y) && rnd() < 0.04) c.set(x, y, SOOT[2]!);
    // the roofline caves in: smooth noise per column
    if (scene.collapse > 0) {
        const knots = Array.from({ length: 10 }, () => rnd());
        for (let x = 0; x < W; x++) {
            const f = x / 7, i = Math.floor(f), t = f - i;
            const v = (knots[i] ?? 0) * (1 - t) + (knots[i + 1] ?? 0) * t;
            const depth = Math.round(Math.max(0, v * scene.collapse * 1.6 - scene.collapse * 0.45) + (rnd() < 0.3 ? 1 : 0));
            let y = 0;
            while (y < W && !subject(x, y)) y++;
            let removed = 0;
            for (; y < W && removed < depth; y++) if (subject(x, y)) { c.set(x, y, null); removed++; }
            if (removed && subject(x, y)) c.set(x, y, "#1a171b");
        }
    }
    // scorched ground, embers
    for (let y = 0; y < W; y++) for (let x = 0; x < W; x++) if (kind(x, y) === "ground" && rnd() < 0.05) c.set(x, y, "#1c1a20");
    for (let i = 0; i < 18; i++) {
        const x = Math.floor(rnd() * W), y = 46 + Math.floor(rnd() * 20);
        if (c.get(x, y)) c.set(x, y, FLAME[i % 3]!);
    }
}

function render(scene: Scene, s: State): string {
    const keys = new Canvas();
    scene.draw(keys, s);
    const rnd = rng(hash(`${scene.slug}-${s}`));
    const c = new Canvas();
    c.p = keys.p.map((k) => (k === null ? null : resolve(k, s, scene)));
    if (s === "burnt") burn(c, keys, scene, rnd);
    scene.after?.(c, s, keys, rnd);
    if (s === "burnt") for (const [x, y, h] of scene.smoke) smoke(c, x, y, h, rnd);
    if (s === "enhanced") for (const [x, y, big] of scene.sparkles) SPARKLE(c, x, y, big);
    return svg(c, `${s === "intact" ? "Intact" : s === "enhanced" ? "Enhanced" : "Burnt-out"} ${scene.noun}`);
}

// One <path> per colour (in order of first appearance), one rect per horizontal run, like house.svg.
function svg(c: Canvas, title: string): string {
    const runs = new Map<string, string[]>();
    for (let y = 0; y < W; y++) for (let x = 0; x < W;) {
        const col = c.get(x, y);
        let w = 1;
        while (col && x + w < W && c.get(x + w, y) === col) w++;
        if (col) { if (!runs.has(col)) runs.set(col, []); runs.get(col)!.push(`M${x} ${y}h${w}v1h-${w}z`); }
        x += w;
    }
    const paths = [...runs].map(([col, d]) => {
        const [hex, op] = col.split("/");
        return `<path fill="${hex}"${op ? ` fill-opacity="${op}"` : ""} d="${d.join("")}"/>`;
    });
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="256" height="256" shape-rendering="crispEdges">\n<title>${title}</title>\n${paths.join("\n")}\n</svg>\n`;
}

const outDir = join(import.meta.dir, "../src/assets/property-art");
mkdirSync(outDir, { recursive: true });
for (const scene of SCENES) for (const s of STATES) {
    const file = `${scene.slug}-${s}.svg`;
    const out = render(scene, s);
    writeFileSync(join(outDir, file), out);
    console.log(`${file.padEnd(44)} ${(out.length / 1024).toFixed(1)} KB`);
}
