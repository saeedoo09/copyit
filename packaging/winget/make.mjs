// Writes the winget manifests for a release: node make.mjs <version> <setup.exe> <outdir>
// Submit the folder it makes to github.com/microsoft/winget-pkgs (see README there).
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

const [version, setup, out] = process.argv.slice(2);
const id = "saeedoo09.copyIT";
const sha = createHash("sha256").update(readFileSync(setup)).digest("hex").toUpperCase();
const url = `https://github.com/saeedoo09/copyit/releases/download/v${version}/${basename(setup)}`;
const dir = join(out, "manifests", "s", "saeedoo09", "copyIT", version);
mkdirSync(dir, { recursive: true });
const head = (type) => `# yaml-language-server: $schema=https://aka.ms/winget-manifest.${type}.1.9.0.schema.json\n\nPackageIdentifier: ${id}\nPackageVersion: ${version}\n`;
const files = {
  [`${id}.yaml`]: `${head("version")}DefaultLocale: en-US\nManifestType: version\nManifestVersion: 1.9.0\n`,
  [`${id}.installer.yaml`]: `${head("installer")}InstallerType: nullsoft
Scope: user
InstallModes:
- interactive
- silent
UpgradeBehavior: install
ReleaseDate: ${new Date().toISOString().slice(0, 10)}
Installers:
- Architecture: x64
  InstallerUrl: ${url}
  InstallerSha256: ${sha}
ManifestType: installer
ManifestVersion: 1.9.0
`,
  [`${id}.locale.en-US.yaml`]: `${head("defaultLocale")}PackageLocale: en-US
Publisher: copyIT
PublisherUrl: https://github.com/saeedoo09
PackageName: copyIT
PackageUrl: https://github.com/saeedoo09/copyit
License: MIT
LicenseUrl: https://github.com/saeedoo09/copyit/blob/main/LICENSE
ShortDescription: A fast, careful file copier for Windows, in Arabic and English.
Description: copyIT copies and moves files with a clear progress window, asks what to do with files that already exist, verifies every copy with BLAKE3 and resumes after a shutdown.
Moniker: copyit
Tags:
- copy
- file-copy
- move
- teracopy-alternative
- arabic
ReleaseNotesUrl: https://github.com/saeedoo09/copyit/releases/tag/v${version}
ManifestType: defaultLocale
ManifestVersion: 1.9.0
`,
  [`${id}.locale.ar-SA.yaml`]: `${head("locale")}PackageLocale: ar-SA
Publisher: copyIT
PackageName: copyIT
License: MIT
ShortDescription: برنامج لنسخ الملفات ونقلها في Windows بسرعة وعناية، بالعربية والإنجليزية.
ManifestType: locale
ManifestVersion: 1.9.0
`,
};
for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, name), text);
console.log(dir);
