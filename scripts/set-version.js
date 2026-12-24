// CI: major.minor from tauri.conf.json, patch = run number.
const fs = require("fs");
const f = "src-tauri/tauri.conf.json";
const c = JSON.parse(fs.readFileSync(f, "utf8"));
const [a, b] = c.version.split(".");
c.version = `${a}.${b}.${process.argv[2]}`;
fs.writeFileSync(f, JSON.stringify(c, null, 2));
if (process.env.GITHUB_ENV) fs.appendFileSync(process.env.GITHUB_ENV, `APP_VERSION=${c.version}\n`);
console.log("Version", c.version);
