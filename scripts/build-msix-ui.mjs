import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import assert from 'node:assert/strict';

const store = process.argv.includes('--store');
const env = { ...process.env, VITE_MOUZI_MSIX_TEST: store ? '0' : '1', VITE_MOUZI_MSIX_STORE: store ? '1' : '0' };
for (const [tool, args] of [
  ['node_modules/typescript/bin/tsc', []],
  ['node_modules/vite/bin/vite.js', ['build', '--outDir', store ? 'artifacts/msix-store-ui' : 'artifacts/msix-ui']],
]) {
  const result = spawnSync(process.execPath, [tool, ...args], { env, stdio: 'inherit' });
  if (result.status !== 0) process.exit(result.status ?? 1);
}

const assets = store ? 'artifacts/msix-store-ui/assets' : 'artifacts/msix-ui/assets';
for (const file of readdirSync(assets).filter(name => name.endsWith('.js'))) {
  assert.doesNotMatch(readFileSync(`${assets}/${file}`, 'utf8'), /ko-fi|paypal\.com|buymeacoffee|github\.com\/sponsors|settings\.about\.support/i,
    'Store translations, panels and links must omit donation requests');
  assert.doesNotMatch(readFileSync(`${assets}/${file}`, 'utf8'), /https?:\/\/(?:ko-fi\.com|paypal\.com|buymeacoffee\.com|github\.com\/sponsors)\//,
    'MSIX builds must not contain external donation destinations');
}
