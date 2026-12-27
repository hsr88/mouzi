import assert from 'node:assert/strict';
import {spawn,execFileSync} from 'node:child_process';
import fs from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import {join} from 'node:path';
import {chromium} from 'playwright';
assert.equal(process.env.RUNNER_ENVIRONMENT,'github-hosted');
assert.equal(process.env.GITHUB_REPOSITORY,'hsr88/mouzi');
const exe=process.env.MOUZI_EXE, tmp=await fs.mkdtemp(join(process.env.RUNNER_TEMP,'sorttest'));
assert(exe.endsWith('mouzi.exe'));
const start=arg=>spawn(exe,[arg],{stdio:'ignore',windowsHide:true});
const child=start('--autostart');
const assertRunning=()=>{assert.equal(child.exitCode,null); process.kill(child.pid,0);};
async function wait(condition,title){
 for(let i=0;i<150;i++){assertRunning();if(await condition())return;await delay(200);}
 throw Error(title);
}
const endpoint='http://127.0.0.1:19235';
const stats=()=>JSON.parse(execFileSync('powershell.exe',['-NoProfile','-Command',
 '$all=Get-CimInstance Win32_PerfFormattedData_PerfProc_Process; $p=$all | Where-Object IDProcess -eq '+child.pid+'; if(!$p){throw "Missing parent"}; $c=@($all | Where-Object CreatingProcessID -eq '+child.pid+'); @{privateMiB=[math]::Round($p.WorkingSetPrivate/1MB,2); children=$c.Count} | ConvertTo-Json -Compress'
],{encoding:'utf8'}));
async function idle(label){
 await delay(8000);
 assertRunning();
 const s=stats();
 console.log(label,s);
 assert.equal(s.children,0);
 assert.equal(await fetch(endpoint+'/json/version',{signal:AbortSignal.timeout(1500)}).then(r=>r.ok,()=>false),false);
}
async function open(){
 const second=start('--settings');
 await wait(()=>fetch(endpoint+'/json/version',{signal:AbortSignal.timeout(800)}).then(r=>r.ok,()=>false),'no CDP');
 const b=await chromium.connectOverCDP(endpoint);
 let p;
 await wait(()=>{p=b.contexts().flatMap(c=>c.pages()).find(x=>x.url().includes('settings'));return !!p},'no settings');
 await p.waitForFunction(()=>!!window.__TAURI_INTERNALS__&&document.body.innerText.includes('Mouzi'));
 await wait(()=>second.exitCode!==null,'second instance failed to exit');
 const invoke=(cmd,args={})=>p.evaluate(({cmd,args})=>window.__TAURI_INTERNALS__.invoke(cmd,args),{cmd,args});
 return {b,p,invoke};
}
async function nativeClose(){
 const did=execFileSync('powershell.exe',['-NoProfile','-Command','(Get-Process -Id '+child.pid+').CloseMainWindow()'],{encoding:'utf8'}).trim();
 assert.equal(did,'True');
}
try{
 await idle('autostart');
 const {invoke,b,p}=await open();
 const prefs=await invoke('get_settings_cmd');
 await invoke('update_settings_cmd',{settings:{...prefs,grace_period_seconds:0,auto_update_enabled:false}});
 const id=await invoke('add_folder_cmd',{path:tmp,mode:'silent'});
 await invoke('add_rule_cmd',{rule:{id:null,name:'Idle test',priority:-100,enabled:true,extensions:['txt'],pattern:null,destination:'Sorted',action:'move',folder_id:id}});
 await nativeClose();
 await wait(()=>p.isClosed()||!b.isConnected(),'first Settings closure failed');
 await idle('after closing Settings');
 await fs.writeFile(join(tmp,'idle.txt'),'hello');
 await wait(()=>fs.access(join(tmp,'Sorted','idle.txt')).then(()=>true,()=>false),'background watch failed');
 assert.equal(await fs.readFile(join(tmp,'Sorted','idle.txt'),'utf8'),'hello');
 console.log('PASS automatic file move with no WebView');
 const next=await open();
 assert((await next.invoke('get_folders_cmd')).some(row=>row.id===id));
 const history=await next.invoke('history_cmd',{filter:{query:'idle.txt'}});
 assert.equal((await next.invoke('undo_selected_cmd',{ids:[history[0].id]}))[0].success,true);
 await next.invoke('show_popup_cmd');
 let popup;
 await wait(()=>{popup=next.b.contexts().flatMap(c=>c.pages()).find(x=>x.url().includes('#/popup'));return !!popup},'popup');
 await popup.waitForFunction(()=>document.body.innerText.includes('Mouzi'));
 await popup.evaluate(()=>window.__TAURI_INTERNALS__.invoke('close_settings'));
 await wait(()=>next.p.isClosed(),'second Settings closure failed');
 await popup.evaluate(()=>{void window.__TAURI_INTERNALS__.invoke('close_popup')}).catch(e=>{if(!String(e).includes('closed'))throw e});
 await idle('after closing popup');
 const last=await open();
 assert.equal(await fs.readFile(join(tmp,'idle.txt'),'utf8'),'hello');
 assert((await last.invoke('get_folders_cmd')).some(row=>row.id===id));
 await nativeClose();
 await idle('after reopening Settings');
 console.log('PASS single instance, Settings recovery, persisted folder and undo, native close, tray popup release');
} finally { if(child.exitCode===null) child.kill(); }

