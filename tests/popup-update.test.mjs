import test from 'node:test';
import assert from 'node:assert/strict';
import { checkPopupUpdate } from '../src/utils/popupUpdate.ts';

function profile() {
  let value = null;
  return { localStorage: {
    getItem: () => value,
    setItem: (_, timestamp) => { value = timestamp; },
  }};
}

test('reopening the popup reuses a recent negative update check for one hour', async (t) => {
  const host = profile();
  let now = Date.UTC(2026, 11, 27);
  t.mock.method(Date, 'now', () => now);
  const check = t.mock.fn(async () => null);
  await checkPopupUpdate(check, host);
  now += 3599999;
  await checkPopupUpdate(check, host);
  assert.equal(check.mock.callCount(), 1);
  now += 1;
  await checkPopupUpdate(check, host);
  assert.equal(check.mock.callCount(), 2);
  now -= 1000;
  await checkPopupUpdate(check, host);
  assert.equal(check.mock.callCount(), 3);
});

test('failed checks and available updates never suppress a fresh popup check', async () => {
  const host = profile();
  await assert.rejects(checkPopupUpdate(async () => { throw Error('offline'); }, host), /offline/);
  const check = async () => ({ version: 'next' });
  const first = await checkPopupUpdate(check, host);
  const second = await checkPopupUpdate(check, host);
  assert.equal(first.version, 'next');
  assert.equal(second.version, 'next');
  assert.notEqual(first, second);
});

test('popup updater still works when local storage is unavailable', async () => {
  const host = { get localStorage() { throw Error('unavailable'); } };
  assert.equal(await checkPopupUpdate(async () => null, host), null);
  const available = { version: 'next' };
  assert.equal(await checkPopupUpdate(async () => available, host), available);
});
