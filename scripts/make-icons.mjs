// Draws the app icons: node scripts/make-icons.mjs (needs Edge, which draws the SVG). Writes
//  - each program's exe icon (variant C, light, its own colour), and
//  - assets/icons/<app>/<a|b|c><look>.ico for the window icons that follow the style and the variant
//    (common/src/icons.rs), listed in the app's .rc under the marker line.
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, dirname, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const art = readFileSync(join(root, "scripts/icons/art.js"), "utf8").replace(/^module\.exports.*$/m, "");

// [id in art.js, exe icon file, .rc file, resource id of the program's icon (0: exe icon only)]
const app = (id, dir, n = 1) => [id, `${dir}app.ico`, `${dir}app.rc`, n];
const APPS = [
  app("app", ""),
  app("topbar", "apps/bar/"),
  ["studio", "assets/icons/studio/studio.ico", "apps/bar/app.rc", 2],
  app("reshell", "apps/host/", 0),
];

// The looks, in the order of common/src/icons.rs: the styles' palettes (common/src/style.rs). `own`: the style is
// neutral, so each app keeps its own colour; otherwise the icons take the style's accent.
const P = (light, own, bg, line, hover, active, accent, text, dim) => ({ light, own, t: { bg, line, hover, active, accent, text, dim } });
const LOOKS = [
  P(false, true, "#161618", "#2E2E32", "#242428", "#2C2C31", "#0A84FF", "#F5F5F7", "#8E8E93"), // dark
  P(true, true, "#F3F3F3", "#C9C9C9", "#EAEAEA", "#D6D6D6", "#0067C0", "#1A1A1A", "#616161"), // light
];
// the prototype's "light" theme: what the exe icons are drawn in
const PAGE_LIGHT = P(true, true, "#EEF2F7", "#C2CDD9", "#E3EAF3", "#D4E0EE", "#0F62FE", "#141D29", "#506074");
const VARIANTS = ["A", "B", "C"];
const EXE_SIZES = [16, 24, 32, 48, 64, 128, 256], WINDOW_SIZES = [16, 20, 24, 32, 48];

const jobs = [];
for (const [id, exe, , n] of APPS) {
  jobs.push({ file: exe, id, v: "C", look: PAGE_LIGHT, sizes: EXE_SIZES });
  if (n) VARIANTS.forEach(v => LOOKS.forEach((look, l) => jobs.push({ file: `assets/icons/${id === "topbar" ? "bar" : id}/${v.toLowerCase()}${l}.ico`, id, v, look, sizes: WINDOW_SIZES })));
}

const page = `<!doctype html><meta charset="utf-8"><pre id="out"></pre><script>
const THEMES = {};
${art}
(async () => {
  const out = [];
  for (const j of ${JSON.stringify(jobs)}) {
    THEMES.x = j.look;
    const pal = palette("x", j.id, j.look.own ? "app" : "theme");
    const svg = svgTemplate(j.v, j.id, "u", null).replace(/\\{\\{(\\w+)\\}\\}/g, (_, k) => {
      if (pal[k] === undefined) throw new Error("no colour " + k);
      return pal[k];
    });
    const frames = [];
    for (const s of j.sizes) {
      const img = new Image();
      img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg.replace("<svg ", '<svg width="' + s + '" height="' + s + '" '));
      await img.decode();
      const c = document.createElement("canvas");
      c.width = c.height = s;
      c.getContext("2d").drawImage(img, 0, 0);
      frames.push(c.toDataURL("image/png").split(",")[1]);
    }
    out.push(frames.join(" "));
  }
  document.getElementById("out").textContent = "BEGIN\\n" + out.join("\\n") + "\\nEND";
})().catch(e => { document.getElementById("out").textContent = "FAIL " + e; });
<\/script>`;

const tmp = mkdtempSync(join(tmpdir(), "nativebar-icons-"));
writeFileSync(join(tmp, "page.html"), page);
const edge = join(process.env["ProgramFiles(x86)"], "Microsoft/Edge/Application/msedge.exe");
const dom = execFileSync(edge, ["--headless=new", "--disable-gpu", `--user-data-dir=${join(tmp, "profile")}`, "--virtual-time-budget=600000",
  "--dump-dom", "file:///" + join(tmp, "page.html").replace(/\\/g, "/")], { maxBuffer: 1 << 28, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).replace(/\r/g, "");
const body = dom.match(/BEGIN\n([\s\S]*)\nEND/);
if (!body) throw new Error("Edge drew nothing: " + dom.match(/<pre id="out">[\s\S]{0,300}/)?.[0]);
const drawn = body[1].split("\n");
if (drawn.length !== jobs.length) throw new Error(`${drawn.length} of ${jobs.length} icons drawn`);

jobs.forEach((j, i) => {
  const pngs = drawn[i].split(" ").map(b => Buffer.from(b, "base64"));
  const head = Buffer.alloc(6 + 16 * pngs.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pngs.length, 4);
  let off = head.length;
  pngs.forEach((png, k) => {
    const e = 6 + 16 * k, s = j.sizes[k] % 256;
    head.writeUInt8(s, e);
    head.writeUInt8(s, e + 1);
    head.writeUInt16LE(1, e + 4);
    head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(png.length, e + 8);
    head.writeUInt32LE(off, e + 12);
    off += png.length;
  });
  const path = join(root, j.file);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, Buffer.concat([head, ...pngs]));
});

const MARK = "// window icons by style and variant (scripts/make-icons.mjs): id * 100 + variant * 10 + look";
for (const rc of new Set(APPS.filter(a => a[3]).map(a => a[2]))) {
  const path = join(root, rc);
  const lines = APPS.filter(a => a[2] === rc).flatMap(([id, , , n]) => VARIANTS.flatMap((v, vi) => LOOKS.map((_, l) =>
    `${n * 100 + vi * 10 + l} ICON "${relative(dirname(path), join(root, "assets/icons", id === "topbar" ? "bar" : id, `${v.toLowerCase()}${l}.ico`)).replace(/\\/g, "/")}"`)));
  const keep = readFileSync(path, "utf8").split(MARK)[0].trimEnd();
  writeFileSync(path, `${keep}\n\n${MARK}\n${lines.join("\n")}\n`);
}
rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
console.log("wrote", jobs.length, "icons");
