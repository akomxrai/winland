// Ставит версию во всех трёх местах: npm run version:set 0.2.1
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const v = process.argv[2];
if (!/^\d+\.\d+\.\d+$/.test(v ?? "")) {
  console.error("Использование: npm run version:set 0.2.1");
  process.exit(1);
}
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const edit = (file, fn) => {
  const p = join(root, file);
  writeFileSync(p, fn(readFileSync(p, "utf8")));
};
edit("package.json", (s) => s.replace(/"version": "[^"]+"/, `"version": "${v}"`));
edit("src-tauri/tauri.conf.json", (s) => s.replace(/"version": "[^"]+"/, `"version": "${v}"`));
edit("src-tauri/Cargo.toml", (s) => s.replace(/^version = "[^"]+"/m, `version = "${v}"`));
console.log(`Версия ${v} записана в package.json, tauri.conf.json и Cargo.toml.\nДальше: git commit, git tag v${v}, git push --tags`);
