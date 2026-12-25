// Writes src-tauri/THIRD-PARTY-NOTICES.txt: the license of every Rust crate and
// npm package that ships in the app, plus llama.cpp. Run by `pnpm bundle` in CI.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dirname, "..");
const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense)/i;
const texts = new Map(); // license text -> packages that use it
const missing = [];

function add(name, license, dir) {
  const files = readdirSync(dir, { withFileTypes: true }).filter((f) => f.isFile() && LICENSE_FILE.test(f.name));
  if (files.length === 0) missing.push(`${name} (${license ?? "license not stated"})`);
  for (const f of files) {
    const text = readFileSync(join(dir, f.name), "utf8").replace(/\r\n/g, "\n").trim();
    if (!texts.has(text)) texts.set(text, new Set());
    texts.get(text).add(`${name} (${license ?? "see below"})`);
  }
}

// Rust: everything reachable from the app through normal dependencies.
const host = /host: (.+)/.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1].trim();
const meta = JSON.parse(
  execFileSync(
    "cargo",
    ["metadata", "--format-version", "1", "--locked", "--filter-platform", host, "--manifest-path", join(root, "src-tauri", "Cargo.toml")],
    { encoding: "utf8", maxBuffer: 1 << 28 },
  ),
);
const packages = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const queue = [meta.resolve.root];
while (queue.length) {
  const id = queue.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
}
seen.delete(meta.resolve.root);
for (const id of [...seen].sort()) {
  const p = packages.get(id);
  add(`${p.name} ${p.version}`, p.license, dirname(p.manifest_path));
}

// npm: the packages bundled into the UI.
const npm = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).dependencies;
for (const name of [...Object.keys(npm), "scheduler"]) {
  let dir = join(root, "node_modules", name);
  if (!existsSync(dir)) dir = join(root, "node_modules", ".pnpm", "node_modules", name);
  const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  // The MPL asks to say where the source code is.
  const source = p.license.startsWith("MPL") ? `, source code: ${p.repository.url.replace(/^git\+|\.git$/g, "")}` : "";
  add(`${name} ${p.version}`, p.license + source, dir);
}

add("YuNet face detection model", "MIT", join(root, "src-tauri", "faces"));
add("Music in Memories", "samples: MIT", join(root, "src", "assets", "music"));

const engine = join(root, "src-tauri", "engine");
if (!existsSync(engine)) throw new Error("Run scripts/fetch-llama-server first");
add("llama.cpp", "MIT", engine);

const line = "=".repeat(78);
const parts = [
  "TidyAI is built from the open source software below.\nAI models are downloaded separately. The Qwen3 models use the Apache License 2.0.",
  ...[...texts].map(([text, names]) => `${line}\n${[...names].join("\n")}\n${line}\n\n${text}`),
];
if (missing.length) parts.push(`${line}\nThese packages name their license but don't include its text:\n${missing.join("\n")}`);
const out = join(root, "src-tauri", "THIRD-PARTY-NOTICES.txt");
writeFileSync(out, parts.join("\n\n") + "\n");
console.log(`${out}: ${seen.size} crates, ${texts.size} license texts, ${missing.length} without a text`);
