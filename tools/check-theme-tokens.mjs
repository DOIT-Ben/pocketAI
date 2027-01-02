// Guards the intentional duplication of dark tokens in src/ui.css:
// the `prefers-color-scheme: dark` block and the `[data-theme="dark"]` block must declare the same values.
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../src/ui.css", import.meta.url), "utf8");

function declarations(block) {
  return new Map(
    [...block.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)].map((m) => [m[1], m[2].trim().replace(/\s+/g, " ")]),
  );
}

const media = css.match(/@media \(prefers-color-scheme: dark\) \{\s*:root:not\(\[data-theme="light"\]\) \{([\s\S]*?)\r?\n  \}\r?\n\}/);
const forced = css.match(/:root\[data-theme="dark"\] \{([\s\S]*?)\r?\n\}/);
if (!media || !forced) {
  console.error("check-theme-tokens: could not locate both dark token blocks in src/ui.css");
  process.exit(2);
}

const a = declarations(media[1]);
const b = declarations(forced[1]);
const problems = [];
for (const key of new Set([...a.keys(), ...b.keys()])) {
  if (a.get(key) !== b.get(key)) problems.push(`${key}: media=${a.get(key) ?? "(missing)"} | data-theme=${b.get(key) ?? "(missing)"}`);
}
if (problems.length) {
  console.error("Dark token blocks differ:\n  " + problems.join("\n  "));
  process.exit(1);
}
console.log(`dark token blocks identical (${a.size} tokens)`);
