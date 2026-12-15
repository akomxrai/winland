// Собирает установщик и кладёт Winland_<версия>_x64-setup.exe в корень проекта.
// В готовый exe не попадают ваши пути вроде C:\Users\<имя>\...: их подменяет компилятор.
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const flags = [];
const home = process.env.USERPROFILE;
if (home) flags.push(`--remap-path-prefix=${home}=~`);
flags.push(`--remap-path-prefix=${root}=winland`, "-C", "link-arg=/PDBALTPATH:winland.pdb");

const env = { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") };
const build = spawnSync("npx", ["tauri", "build", "--bundles", "nsis"], { cwd: root, env, stdio: "inherit", shell: true });
if (build.status !== 0) process.exit(build.status ?? 1);
await import("./copy-installer.mjs");
