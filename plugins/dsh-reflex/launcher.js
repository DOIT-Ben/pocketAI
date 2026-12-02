import { stat } from 'node:fs/promises';
import path from 'node:path';
import { spawn } from 'node:child_process';

/** Locate only the configured or standard installed Windows application. */
export async function findExecutable({ platform = process.platform, env = process.env, inspect = stat } = {}) {
  if (platform !== 'win32') return { available: false, reason: 'windows-only' };
  const candidates = env.REFLEX_EXECUTABLE ? [env.REFLEX_EXECUTABLE] : env.LOCALAPPDATA ? [
    path.win32.join(env.LOCALAPPDATA, 'Programs', 'pocketAI', 'pocketAI.exe'),
    path.win32.join(env.LOCALAPPDATA, 'Programs', 'DeepSeek-Reflex', 'DeepSeek-Reflex.exe'),
  ] : [];
  for (const executable of candidates) {
    const base = path.win32.basename(executable).toLowerCase();
    if (!path.win32.isAbsolute(executable) || !['pocketai.exe', 'deepseek-reflex.exe', 'deepseekfloat.exe'].includes(base)) continue;
    try {
      if ((await inspect(executable)).isFile()) return { available: true, executable };
    } catch { /* Continue to the other known layout if it exists. */ }
  }
  return { available: false, reason: 'not-installed' };
}

/** Wake the same Reflex instance without shell interpolation, text arguments, or API calls. */
export function launchExecutable(executable, start = spawn) {
  return new Promise((resolve, reject) => {
    const child = start(executable, [], { detached: true, windowsHide: true, shell: false, stdio: 'ignore' });
    child.once('error', reject);
    child.once('spawn', () => { child.unref(); resolve(); });
  });
}
