// Development harness: only the installed MSIX test executable, never the user's browser or stable Mouzi.
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { mkdir, writeFile, readFile, access } from 'node:fs/promises';
import { resolve, join } from 'node:path';

assert.ok(process.argv[2], 'Pass the test artifact runtime directory');
const store = process.argv.includes('--store');
const packageVersion = store ? '1.3.1.0' : '1.2.2.0';
const binary = store ? 'mouzi-store.exe' : 'mouzi-msix-test.exe';
const output = resolve(process.argv[2]);
assert.ok(output.startsWith(resolve(store ? 'artifacts/msix-store' : 'artifacts/msix-test') + '\\'));
const installed = JSON.parse(await readFile(join(output, 'installed-package.json'), 'utf8'));
assert.equal(installed.PackageFullName, `hsr88.Mouzi_${packageVersion}_x64__qwq95asahfp18`);
const exe = join(installed.InstallLocation, binary);
assert.equal(process.env.RUNNER_ENVIRONMENT, 'github-hosted');
assert.equal(exe, resolve(output,'../unpacked/mouzi-store.exe'));
const { chromium } = await import('playwright');
const fixture = join(output, `fixture-${Date.now()}`);
await mkdir(fixture, { recursive: true });
const pid=Number(execFileSync('powershell.exe',['-NoProfile','-File','tests/activate-store.ps1'],{encoding:'utf8'}).trim());
assert.ok(pid>0);
let browser, page, folderId, ruleId, originalSettings;
const results = [];
const network = [];
const errors = [];
const record = name => { results.push(name); console.log(`PASS: ${name}`); };
const invokeOn = async (target, cmd, args = {}) => {
  let timer;
  try {
    return await Promise.race([
      target.evaluate(({ cmd, args }) => window.__TAURI_INTERNALS__.invoke(cmd, args), { cmd, args }),
      new Promise((_, reject) => { timer = setTimeout(() => reject(Error(`IPC timed out: ${cmd}`)), 12000); }),
    ]);
  } finally { clearTimeout(timer); }
};
const invoke = (cmd, args = {}) => invokeOn(page, cmd, args);
const exists = path => access(path).then(() => true, () => false);
async function until(check, message, count = 150) {
  for (let i = 0; i < count; i++) {
    process.kill(pid, 0);
    if (await check()) return;
    await new Promise(r => setTimeout(r, 200));
  }
  throw Error(message);
}
try {

  const identity = JSON.parse(execFileSync('powershell.exe', ['-NoProfile', '-File', join(output, 'process-identity.ps1'), '-ProcessId', String(pid)], { encoding: 'utf8', windowsHide: true }));
  assert.equal(identity.packageFullName, installed.PackageFullName);
  await writeFile(join(output, 'running-process.json'), JSON.stringify(identity, null, 2));
  record('Running installed executable with real MSIX package identity');
  await until(async () => { try { return (await fetch('http://127.0.0.1:19226/json/version')).ok; } catch { return false; } }, 'MSIX WebView did not start');
  browser = await chromium.connectOverCDP('http://127.0.0.1:19226');
  await until(async () => { page = browser.contexts().flatMap(c => c.pages()).find(p => p.url().includes('settings')); return !!page; }, 'Settings WebView missing');
  for (const context of browser.contexts()) {
    context.on('request', req => { if (/^https?:/.test(req.url()) && !req.url().includes('tauri.localhost') && !req.url().includes('ipc.localhost')) network.push(req.url()); });
  }
  page.on('pageerror', error => errors.push(error.message));
  await page.waitForFunction(() => !!window.__TAURI_INTERNALS__);
  assert.deepEqual(await invoke('get_folders_cmd'), [], 'Refuse to touch existing MSIX watched folders');
  assert.deepEqual(await invoke('get_logs_cmd', { limit: 1 }), [], 'Refuse to clear an existing test history');
  originalSettings = await invoke('get_settings_cmd');
  await writeFile(join(output, 'original-test-settings.json'), JSON.stringify(originalSettings, null, 2));
  assert.equal(originalSettings.autostart, false);
  assert.equal(originalSettings.auto_update_enabled, false);
  assert.equal((await invoke('get_version_cmd'))[0], store ? '0.3.1' : '0.3.1 (MSIX test)');
  assert.deepEqual(await invoke('explorer_integration_status_cmd'), [false, false]);
  if (store) {
    await invoke('enable_autostart_cmd');
    assert.equal(await invoke('is_autostart_enabled_cmd'), true);
    assert.equal((await invoke('get_settings_cmd')).autostart, true);
    await invoke('disable_autostart_cmd');
    assert.equal(await invoke('is_autostart_enabled_cmd'), false);
    await invoke('update_settings_cmd', {settings: {...originalSettings, auto_update_enabled: true, autostart: true}});
    assert.equal((await invoke('get_settings_cmd')).auto_update_enabled, false);
    assert.equal((await invoke('get_settings_cmd')).autostart, false);
    record('Packaged Windows StartupTask enables/disables; saved settings cannot enable GitHub updater or override Windows startup state');
  } else { await assert.rejects(invoke('enable_autostart_cmd'), /unavailable/); }
  await assert.rejects(invoke('explorer_integration_cmd', { enabled: true }), /unavailable/);
  await assert.rejects(invoke('plugin:updater|check'), /not found|not allowed|not registered/i);
  record('Fresh isolated profile; no watched folders; updater and Explorer blocked');
  await page.getByText(store ? 'Choose a folder to start organizing.' : 'MSIX test: separate settings;', { exact: false }).waitFor();
  await page.screenshot({ path: join(output, 'msix-settings.png'), animations: 'disabled' });
  record('Settings UI renders the appropriate distribution notice');
  await page.getByRole('button',{name:'About',exact:true}).click();
  await page.getByText('0.3.1',{exact:true}).waitFor();
  await page.getByText('2026-12-27',{exact:true}).waitFor();
  assert.doesNotMatch(await page.locator('body').innerText(),/ko-fi|paypal|buymeacoffee|github sponsors/i);
  await page.screenshot({path:join(output,'about.png')});
  record('Store About shows version 0.3.1 without external donation controls');

  folderId = await invoke('add_folder_cmd', { path: fixture, mode: 'suggest' });
  ruleId = await invoke('add_rule_cmd', { rule: { id: null, name: 'MSIX runtime test', priority: -100, enabled: true, extensions: ['txt, ,'], pattern: null, destination: 'Sorted', action: 'move', folder_id: folderId } });
  assert.deepEqual((await invoke('get_rules_cmd')).find(r => r.id === ruleId).extensions, ['txt']);
  const file = join(fixture, 'document.txt');
  await writeFile(file, 'MSIX test document');
  await until(async () => (await invoke('get_pending_files_cmd')).some(([, name]) => name === 'document.txt'), 'Suggest watcher did not queue file');
  assert.equal(await exists(file), true);
  const plan = await invoke('preview_cmd', { paths: [file] });
  assert.equal(plan.entries.length, 1);
  assert.equal(await exists(file), true);
  assert.equal((await invoke('apply_preview_cmd', { id: plan.id, selected: [plan.entries[0].id] }))[0].success, true);
  assert.equal(await exists(file), false);
  assert.equal(await readFile(join(fixture, 'Sorted/document.txt'), 'utf8'), 'MSIX test document');
  const history = await invoke('history_cmd', { filter: { query: 'document.txt' } });
  assert.equal(history.length, 1);
  assert.equal((await invoke('undo_selected_cmd', { ids: [history[0].id] }))[0].success, true);
  assert.equal(await exists(file), true);
  record('Suggest watcher, preview, move, history and undo on real temporary files');

  await invoke('update_settings_cmd', { settings: { ...originalSettings, grace_period_seconds: 0 } });
  await invoke('update_folder_mode_cmd', { id: folderId, mode: 'silent' });
  const automatic = join(fixture, 'automatic.txt');
  await writeFile(automatic, 'MSIX automatic watcher');
  await until(() => exists(join(fixture, 'Sorted/automatic.txt')), 'Automatic watcher did not move file');
  assert.equal(await exists(file), true, 'Undo must not immediately move the original again');
  await invoke('update_folder_mode_cmd', { id: folderId, mode: 'manual' });
  const automaticHistory = await invoke('history_cmd', { filter: { query: 'automatic.txt' } });
  assert.equal((await invoke('undo_selected_cmd', { ids: automaticHistory.map(x => x.id) }))[0].success, true);
  const manual = join(fixture, 'manual.txt');
  await writeFile(manual, 'manual preview');
  const manualPlan = await invoke('preview_cmd', { paths: [manual] });
  assert.equal(manualPlan.entries.length, 1);
  await invoke('discard_preview_cmd', { id: manualPlan.id });
  assert.equal(await exists(manual), true);
  record('Automatic organization, undo without immediate repeat, manual preview without moving');

  const rule = (await invoke('get_rules_cmd')).find(r => r.id === ruleId);
  await invoke('update_rule_cmd', { rule: { ...rule, action: 'rename', options: { rename_template: 'renamed-{stem}.{extension}' } } });
  const rename = join(fixture, 'rename.txt');
  await writeFile(rename, 'rename only');
  const renamePlan = await invoke('preview_cmd', { paths: [rename] });
  assert.equal((await invoke('apply_preview_cmd', { id: renamePlan.id, selected: [renamePlan.entries[0].id] }))[0].success, true);
  assert.equal(await exists(join(fixture, 'renamed-rename.txt')), true);
  const renameHistory = await invoke('history_cmd', { filter: { query: 'rename.txt' } });
  assert.equal((await invoke('undo_selected_cmd', { ids: renameHistory.map(x => x.id) }))[0].success, true);
  record('Rename-only action and undo');

  const pages = () => browser.contexts().flatMap(c => c.pages());
  assert.equal(pages().some(p => p.url() === 'http://tauri.localhost/'), false, 'Unexpected hidden main WebView');
  for (let cycle = 0; cycle < 5; cycle++) {
    await Promise.all([invoke('show_popup_cmd'), invoke('show_popup_cmd')]);
    let popup;
    await until(async () => { popup = pages().find(p => p.url().includes('#/popup')); return !!popup; }, 'Popup failed to open');
    await popup.waitForFunction(() => !!window.__TAURI_INTERNALS__ && document.body.innerText.includes('Mouzi'));
    assert.equal(pages().filter(p => p.url().includes('#/popup')).length, 1);
    if (!cycle) await popup.screenshot({path:join(output,'msix-popup.png'), animations:'disabled'});
    const oldSettings = page;
    await invokeOn(popup,'close_settings');
    await until(async () => oldSettings.isClosed(), 'Settings did not close');
    await invokeOn(popup,'show_review_cmd',{paths:[]});
    await until(async () => { page = pages().find(p => p.url().includes('settings')); return !!page; }, 'Settings failed to reopen');
    await page.waitForFunction(() => !!window.__TAURI_INTERNALS__ && document.body.innerText.includes('Mouzi'));
    assert.equal((await invoke('get_folders_cmd')).some(x => x.id === folderId), true);
    await invoke('close_popup');
    await until(async () => popup.isClosed(), 'Popup WebView was not released');
  }
  await page.screenshot({path:join(output,'msix-reopened-settings.png'), animations:'disabled'});
  record('Five popup destroy/recreate and Settings close/reopen cycles with no main WebView or duplicates; saved state preserved');
  assert.deepEqual(errors, []);
  assert.equal(network.some(url => /github|latest\.json|google-analytics/.test(url)), false);
  record('No observed JS errors or updater/analytics traffic during tests');
  await writeFile(join(output, 'runtime-result.json'), JSON.stringify({ success: true, results, fixture, errors, network }, null, 2));
} catch (error) {
  await writeFile(join(output, 'runtime-result.json'), JSON.stringify({ success: false, error: String(error), stack: error.stack, results, fixture, errors, network }, null, 2));
  throw error;
} finally {
  try {
    if (originalSettings?.autostart === false && page && !page.isClosed() && store) await invoke('disable_autostart_cmd');
    if (page && !page.isClosed() && folderId) {
      if (originalSettings) await invoke('update_settings_cmd', { settings: originalSettings });
      await invoke('remove_folder_cmd', { id: folderId });
      if (ruleId) await invoke('delete_rule_cmd', { id: ruleId });
      await invoke('clear_logs_cmd');
    }
  } catch (error) {
    console.error('Cleanup requires a restart of the test app:', String(error));
  } finally {
    try { if (browser) await browser.close(); }
    finally { try { process.kill(pid); } catch {} }
  }
}
