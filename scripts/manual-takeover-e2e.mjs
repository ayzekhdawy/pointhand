// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
// Manual takeover check (P5). Needs a person at the keyboard, Python with Tkinter,
// and a built client (cd client && npm run build).
// 1. A long stroke starts; move the REAL mouse: the stroke must stop and release the button.
// 2. Keep still: the next stroke runs once you are idle.
// 3. Press Escape ONCE: nothing stops (double mode). Then press Escape TWICE quickly: everything stops.
// Prints a results table. Uses PointHand MCP with POINTHAND_TAKEOVER=1 and POINTHAND_STOP_MODE=double.
import {Client} from '../client/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js';
import {StdioClientTransport} from '../client/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js';
import {spawn} from 'node:child_process';
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const out=resolve(root,'.scratch');mkdirSync(out,{recursive:true});
const log=resolve(out,'takeover-'+Date.now()+'.jsonl');
const fixture=spawn('python',[resolve(root,'tests/e2e/target_app.py'),log],{stdio:'ignore',windowsHide:true});
const c=new Client({name:'pointhand-takeover-test',version:'1'});
const pause=ms=>new Promise(r=>setTimeout(r,ms));
const events=()=>{try{return readFileSync(log,'utf8').trim().split('\n').map(JSON.parse);}catch{return [];}};
async function waitFor(read,tries=100){for(let i=0;i<tries;i++){const v=await read();if(v)return v;await pause(50);}return null;}
const say=text=>console.log('\n>>> '+text);
const rows=[];const row=(check,expected,actual,pass)=>rows.push({check,expected,actual:String(actual),pass:pass?'PASS':'FAIL'});
try {
 await pause(5000);
 await waitFor(()=>events().find(e=>e.kind==='ready'));
 await c.connect(new StdioClientTransport({command:process.execPath,args:[resolve(root,'client/dist/index.js')],env:{...process.env,POINTHAND_ALLOW:'python.exe',POINTHAND_TAKEOVER:'1',POINTHAND_STOP_MODE:'double'}}));
 const tool=async(name,args={})=>{const r=await c.callTool({name,arguments:args});const text=r.content.find(p=>p.type==='text')?.text??'';let value;try{value=JSON.parse(text);}catch{value=text;}return {error:r.isError?text:null,value};};
 const guard=async()=>(await tool('guard_status')).value;
 const g0=await guard();
 row('guard reports double mode','double',g0.stop_mode,g0.stop_mode==='double');
 row('guard reports takeover on',true,g0.takeover,g0.takeover===true);
 const [win]=(await tool('list_windows',{query:'pointhand-e2e-target'})).value;const id=win.id;
 const at=events().length;await tool('press_key',{window_id:id,key:'F9'});
 const ready=await waitFor(()=>events().slice(at).find(e=>e.kind==='ready'));
 const moved=(await tool('get_window',{window_id:id})).value;const [l,t]=moved.rect;const [x,y]=ready.canvas;
 const strokes=n=>({window_id:id,strokes:Array.from({length:n},(_,i)=>[x+40-l,y+40+(i%8)*12-t,x+360-l,y+40+(i%8)*12-t]),hold_ms:60,settle_ms:30});

 say('Step 1: a long stroke starts in 3 seconds. When it starts, MOVE YOUR MOUSE.');
 await pause(3000);
 const before=g0.takeovers??0;const start=events().length;const t0=performance.now();
 const first=await tool('draw_strokes',strokes(60));
 const took=performance.now()-t0;const g1=await guard();
 const aborted=Boolean(first.error&&/user_takeover/.test(first.error));
 row('stroke stopped by your mouse','user_takeover',first.error?first.error.slice(0,60):'finished',aborted);
 row('takeover counted','> '+before,g1.takeovers,g1.takeovers>before);
 row('pause latency (upper bound, ms)','<= 50 + reply time',g1.physical_idle_ms,aborted);
 const delivered=events().slice(start);
 const released=delivered.some(e=>e.kind==='button_state'&&!e.left_down)||delivered.filter(e=>e.kind==='press').length===delivered.filter(e=>e.kind==='release').length;
 row('left button released after takeover',true,released,released);
 row('time until the stroke stopped (ms)','short',Math.round(took),aborted);

 say('Step 2: KEEP STILL. The next stroke runs once you are idle.');
 await pause(1500);
 const second=await tool('draw_strokes',strokes(2));
 row('next stroke runs after you stop','ok',second.error?second.error.slice(0,60):'ok',!second.error);

 say('Step 3a: press Escape ONCE now (5 seconds).');
 await pause(5000);
 const g3=await guard();
 row('one Escape does not stop (double mode)',false,g3.stopped,g3.stopped===false);
 say('Step 3b: press Escape TWICE quickly now (10 seconds).');
 const stopped=await waitFor(async()=>(await guard()).stopped===true,200);
 row('two Escapes stop everything',true,Boolean(stopped),Boolean(stopped));
 const after=await tool('draw_strokes',strokes(1));
 row('actions refused after the stop','stopped',after.error?after.error.slice(0,40):'ran',Boolean(after.error&&/stopped/.test(after.error)));
} finally {
 console.table(rows);
 writeFileSync(resolve(out,'manual-takeover-e2e.json'),JSON.stringify(rows,null,2));
 await c.close().catch(()=>{});fixture.kill();
}
