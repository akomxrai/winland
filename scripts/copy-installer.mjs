// Копирует свежий установщик из src-tauri/target/release/bundle/nsis в корень проекта.
import { copyFileSync, existsSync, readdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const dir = join(root, "src-tauri", "target", "release", "bundle", "nsis");
if (!existsSync(dir)) {
  console.error(`Не найдена папка ${dir}: сборка установщика не удалась.`);
  process.exit(1);
}
const files = readdirSync(dir)
  .filter((f) => f.endsWith("-setup.exe"))
  .map((f) => ({ f, t: statSync(join(dir, f)).mtimeMs }))
  .sort((a, b) => b.t - a.t);
if (!files.length) {
  console.error("В папке сборки нет файла *-setup.exe.");
  process.exit(1);
}
copyFileSync(join(dir, files[0].f), join(root, files[0].f));
console.log(`\nГотово: ${join(root, files[0].f)}`);
