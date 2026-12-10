'use strict';
const {execFileSync,spawnSync}=require('node:child_process');
const fs=require('node:fs');
const path=require('node:path');
const {sizeKind,sizeInventory,renderSizeInventory}=require('./ci-file-ratchet.cjs');

const TOOL='.github/tools/rust-syntax-budget/';
const SCRIPT='.github/scripts/rust-syntax-budget.cjs';
const MANIFEST=path.resolve(__dirname,'../tools/rust-syntax-budget/Cargo.toml');
const git=(...args)=>execFileSync('git',args,{encoding:'utf8',maxBuffer:64*1024*1024});

function parseDiff(raw){
 const fields=raw.split('\0');
 if(fields.at(-1)==='')fields.pop();
 const rows=[];
 for(let i=0;i<fields.length;){
  const status=fields[i++],first=fields[i++];
  if(!status||!first)throw Error('Malformed Git name-status record');
  const moved=/^[RC]/.test(status);
  const to=moved?fields[i++]:status==='D'?null:first;
  if(moved&&!to)throw Error('Missing Git rename destination');
  rows.push({status,from:/^[AC]/.test(status)?null:first,to});
 }
 return rows;
}
const isTool=p=>p&&(p===SCRIPT||p.startsWith(TOOL));
function plan(rows,tree,forceInventory=false){
 const changedTool=rows.some(r=>isTool(r.from)||isTool(r.to));
 const inventory=changedTool||forceInventory;
 const pairs=inventory
  ?tree.filter(p=>sizeKind(p)==='production').map(p=>['',p])
  :rows.filter(r=>r.to&&sizeKind(r.to)==='production')
   .map(r=>[r.from&&sizeKind(r.from)==='production'?r.from:'',r.to]);
 return {inventory,changedTool,pairs};
}

function executionPlan(rows,tree,forceInventory=false){
 const selected=plan(rows,tree,forceInventory);
 const scans=[];
 if(selected.inventory&&selected.pairs.length)scans.push({mode:'inventory',pairs:selected.pairs});
 // Tool+production changes must still pass the normal length comparison.
 const delta=rows.filter(r=>r.to&&sizeKind(r.to)==='production')
  .map(r=>[r.from&&sizeKind(r.from)==='production'?r.from:'',r.to]);
 if(delta.length)scans.push({mode:'delta',pairs:delta});
 return {changedTool:selected.changedTool,scans};
}

function publishReport(result,summary){
 const report=result.stdout||'';
 process.stdout.write(report);
 if(summary)fs.appendFileSync(summary,'\n'+report+'\n');
 if(result.error)throw result.error;
 if(result.status!==0)throw Error('Rust syntax budget '+(result.signal||'exit '+result.status));
}

function run(base,head,summary,forceInventory=false){
 const rows=parseDiff(git('diff','--name-status','-z','--find-renames',base,head));
 const inventory=forceInventory||rows.some(r=>isTool(r.from)||isTool(r.to));
 const tree=inventory?git('ls-tree','-r','--name-only','-z',head).split('\0').filter(Boolean):[];
 const selected=executionPlan(rows,tree,forceInventory);
 // Only the four lock-pinned parser crates; not the application workspace.
 // Hosted Linux runners already have the stable Rust toolchain.
 if(selected.changedTool)execFileSync('cargo',['+stable','test','--locked','--manifest-path',MANIFEST],{stdio:'inherit'});
 if(!selected.scans.length){
  const message='Rust syntax budget: no owned production Rust paths changed.\n';
  process.stdout.write(message);
  if(summary)fs.appendFileSync(summary,message);
  return;
 }
 for(const scan of selected.scans){
  const input=scan.pairs.flatMap(x=>x).join('\0')+'\0';
  const result=spawnSync('cargo',['+stable','run','--quiet','--locked','--manifest-path',MANIFEST,
   '--',base,head,scan.mode],{input,encoding:'utf8',stdio:['pipe','pipe','inherit'],maxBuffer:8*1024*1024});
  publishReport(result,summary);
 }
 if(inventory){
  const report=renderSizeInventory(sizeInventory(process.cwd(),head));
  process.stdout.write(report);
  if(summary)fs.appendFileSync(summary,'\n'+report+'\n');
 }
}
if(require.main===module){
 const opts=Object.fromEntries(process.argv.slice(2).map(s=>{
  if(s==='--all')return ['all',true];
  const i=s.indexOf('=');
  if(!s.startsWith('--')||i<3)throw Error('Use --base=SHA --head=SHA [--summary=PATH] [--all]');
  return [s.slice(2,i),s.slice(i+1)];
 }));
 if(!opts.base||!opts.head)throw Error('Missing --base or --head');
 run(opts.base,opts.head,opts.summary,opts.all);
}
module.exports={parseDiff,plan,executionPlan,publishReport};
