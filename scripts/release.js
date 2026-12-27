#!/usr/bin/env node

const fs = require("node:fs");
const path = require("node:path");

const repoRoot = path.resolve(__dirname, "..");
const cargoPackageVersion = /(^\[package\][\s\S]*?^version\s*=\s*")([^"]+)(")/m;
const cargoLockVersion = /(^\[\[package\]\]\r?\nname = "matrix-iptv"\r?\nversion = ")([^"]+)(")/m;

function fail(message) {
  console.error(`[release] ${message}`);
  process.exit(1);
}

function jsonFile(file, fields) {
  const filename = path.join(repoRoot, file);
  const data = JSON.parse(fs.readFileSync(filename, "utf8"));
  const versions = fields.map((parts) => {
    const object = parts.slice(0, -1).reduce((parent, key) => parent[key], data);
    const key = parts.at(-1);
    if (typeof object[key] !== "string") fail(`Missing ${parts.join(".")} in ${file}`);
    return {
      label: `${file} (${parts.join(".")})`,
      value: object[key],
      set: (version) => { object[key] = version; },
    };
  });
  return {
    versions,
    save: () => fs.writeFileSync(filename, `${JSON.stringify(data, null, 2)}\n`),
  };
}

function cargoFile(file, pattern) {
  const filename = path.join(repoRoot, file);
  let content = fs.readFileSync(filename, "utf8");
  const match = content.match(pattern);
  if (!match) fail(`Missing Matrix IPTV package version in ${file}`);
  return {
    versions: [{
      label: file,
      value: match[2],
      set: (version) => {
        content = content.replace(pattern, (_, before, _old, after) => before + version + after);
      },
    }],
    save: () => fs.writeFileSync(filename, content),
  };
}

const args = process.argv.slice(2);
if (args.length === 0 || (args.length === 1 && ["-h", "--help"].includes(args[0]))) {
  console.log(`Usage:
  npm run release:update -- <version>
  node scripts/release.js --check v<version>

Update versions locally, then commit and push the release commit to the default
branch. Run the "Release Build" workflow with tag_name=v<version>.`);
  process.exit(0);
}

const check = args[0] === "--check";
const arg = check ? args[1] : args[0];
const versionPattern = "(?:0|[1-9][0-9]*)";
const versionRe = new RegExp(`^${check ? "v" : ""}${versionPattern}\\.${versionPattern}\\.${versionPattern}$`);
if (args.length !== (check ? 2 : 1) || !arg || arg.trim() !== arg || !versionRe.test(arg)) {
  fail("Expected a version like 4.3.19, or --check v4.3.19.");
}
const version = check ? arg.slice(1) : arg;
const files = [
  cargoFile("Cargo.toml", cargoPackageVersion),
  cargoFile("Cargo.lock", cargoLockVersion),
  jsonFile("package.json", [["version"]]),
  jsonFile("packages/officebeats-matrix-iptv-cli/package.json", [
    ["version"], ["dependencies", "matrix-iptv"],
  ]),
];
if (fs.existsSync(path.join(repoRoot, "package-lock.json"))) {
  files.push(jsonFile("package-lock.json", [["version"], ["packages", "", "version"]]));
}

for (const file of files) {
  const mismatches = file.versions.filter((field) => field.value !== version);
  if (mismatches.length === 0) continue;
  if (check) {
    fail(`${mismatches[0].label} is ${mismatches[0].value}; expected ${version}.`);
  }
  mismatches.forEach((field) => field.set(version));
  file.save();
}
console.log(check
  ? `[release] All versions match v${version}.`
  : `[release] Versions set to ${version}; review and commit before dispatching the release.`);
