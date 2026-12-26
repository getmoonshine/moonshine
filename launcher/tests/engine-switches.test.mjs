import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

// The launcher passes on only the names it knows: a switch it does not know does nothing.
test('the launcher knows every switch of the Engine page', () => {
  const page = readFileSync(new URL('../src/pages/engine.ts', import.meta.url), 'utf8');
  const config = readFileSync(new URL('../src-tauri/src/config.rs', import.meta.url), 'utf8');
  const lists = [...config.matchAll(/const ENGINE_(?:RULES|ADOPTED|OPTIONS): &\[&str\] = &\[([\s\S]*?)\];/g)].map((m) => m[1]).join();
  const keys = [...page.matchAll(/key: '(LARP_[A-Z0-9_]+)'/g)].map((m) => m[1]);
  assert.ok(keys.length > 20);
  assert.deepEqual(keys.filter((key) => !lists.includes(`"${key}"`)), []);
});
