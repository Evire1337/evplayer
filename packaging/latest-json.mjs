// Writes latest.json, which every installed EvPlayer reads to find its update, from the
// signatures of a release's files. The computers build at the same time, so the file is made
// once, at the end; a missing signature stops the release instead of leaving a system without
// updates.
//
//   node packaging/latest-json.mjs <folder with the .sig files> <version> <address of the files>
import fs from "node:fs";
import path from "node:path";

const [dir, version, base] = process.argv.slice(2);
const files = {
  // 0.7.6 and older (Tauri) look for the first two: the installer with the native player
  "windows-x86_64": `EvPlayer_${version}_x64-setup.exe`,
  "windows-x86_64-nsis": `EvPlayer_${version}_x64-setup.exe`,
  // the native player replaces its own program file
  "windows-x86_64-native": `EvPlayer-${version}-native-x64.exe`,
  "linux-x86_64": `EvPlayer_${version}_amd64.AppImage`,
  "linux-x86_64-appimage": `EvPlayer_${version}_amd64.AppImage`,
  "linux-x86_64-deb": `EvPlayer_${version}_amd64.deb`,
  "linux-x86_64-rpm": `EvPlayer-${version}-1.x86_64.rpm`,
  "linux-aarch64": `EvPlayer_${version}_aarch64.AppImage`,
  "linux-aarch64-appimage": `EvPlayer_${version}_aarch64.AppImage`,
  "linux-aarch64-deb": `EvPlayer_${version}_arm64.deb`,
  "linux-aarch64-rpm": `EvPlayer-${version}-1.aarch64.rpm`,
};
const platforms = {};
for (const [platform, name] of Object.entries(files)) {
  const signature = fs.readFileSync(path.join(dir, `${name}.sig`), "utf8").trim();
  if (!signature) throw new Error(`${name}.sig is empty`);
  platforms[platform] = { signature, url: `${base}/${name}` };
}
fs.writeFileSync("latest.json", JSON.stringify({ version, notes: "", pub_date: new Date().toISOString(), platforms }, null, 2));
