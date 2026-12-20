// npm uses the same lock and verifier as the CLI and the release packager.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./resources.py", import.meta.url));
const commands = process.platform === "win32"
  ? [["py", "-3"], ["python"], ["python3"]]
  : [["python3"], ["python"]];
for (const [python, ...options] of commands) {
  const probe = spawnSync(python, [...options, "-c", "import sys; sys.exit(sys.version_info < (3,10))"]);
  if (probe.status !== 0) continue;
  const result = spawnSync(python, [...options, script], {stdio: "inherit"});
  process.exit(result.status ?? 1);
}
console.error("Python 3.10+ is required to verify the Trouble Magician build resources.");
process.exit(1);
