'use strict';
const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const os=require('node:os');
const path=require('node:path');
const cp=require('node:child_process');
const {own,metrics,dependencies,compare,assess,report}=require('./architecture-budget.cjs');
test('filters vendored, generated and test source from production budgets',()=>{
  assert.equal(own('aquilum-app/core/src/sync/read.rs'),true);
  for(const p of ['aquilum-app/native/vendor/lib.rs','aquilum-app/core/src/sync/fault_tests.rs',
    'aquilum-app/native/src/ui/generated.rs','aquilum-app/core/tests/file.rs',
    '.github/bench/bench.rs']) assert.equal(own(p),false,p);
});
test('measures distinct outbound modules and reexports',()=>{
  const m=metrics('use crate::sync::A;\nuse crate::sync::B;\npub use crate::search::C;\npub mod foo;\n// crate::ignored::X\n');
  assert.equal(m.fanout,2);
  assert.equal(m.exports,1);
  assert.equal(m.children,1);
  assert.equal(m.lines,5);
});
test('size diagnostics are delegated to the separate file ratchet',()=>{
  const base='fn a() {}\n'.repeat(850);
  assert.deepEqual(compare('a.rs',base,base).notes,[]);
  assert.deepEqual(compare('a.rs',base,base+'fn b() {}\n'.repeat(151)).notes,[]);
  assert.deepEqual(compare('a.rs',null,'fn b() {}\n'.repeat(601)).notes,[]);
});
test('warns on fanout growth, not fanout alone',()=>{
  const src=n=>Array.from({length:n},(_,i)=>'use crate::mod'+i+'::A;').join('\n');
  assert.equal(compare('a.rs',src(9),src(9)).notes.length,0);
  assert.equal(compare('a.rs',src(4),src(5)).notes.length,0);
  assert.match(compare('a.rs',src(5),src(6)).notes[0],/above 5/);
  assert.match(compare('a.rs',src(8),src(9)).notes[0],/above 8/);
  assert.equal(compare('a.rs',src(9),src(8)).notes.length,0);
});
test('Cargo dependency counts exclude dev dependencies and deduplicate target sections',()=>{
  const s='[dependencies]\nserde=\"1\"\n[dev-dependencies]\ntempfile=\"3\"\n[target.\x27cfg(unix)\x27.dependencies]\nrustix=\"0.38\"\n';
  assert.deepEqual([...dependencies(s)].sort(),['rustix','serde']);
});
test('growth warnings do not fail or penalize deleted source',()=>{
  const rows=[compare('x.rs','fn x(){}\n'.repeat(900),null)];
  const diff=assess(rows,[]);
  assert.equal(diff.netLines,-900);
  assert.equal(diff.notes.length,0);
  assert.match(report(diff),/advisory only/);
  const newFiles=Array.from({length:11},(_,i)=>compare('x'+i+'.rs',null,'fn x(){}\n'.repeat(50)));
  const large=assess(newFiles,['a','b','c']);
  assert.equal(large.notes.length,3);
});
test('CLI compares base and head of a real minimal git repository',()=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'akula-budget-'));
  function git(args){return cp.execFileSync('git',args,{cwd:root,encoding:'utf8'}).trim();}
  try {
    git(['init','-q']);
    git(['config','user.name','CI']);
    git(['config','user.email','ci@example.invalid']);
    const file=path.join(root,'aquilum-app/core/src/sync/file.rs');
    fs.mkdirSync(path.dirname(file),{recursive:true});
    fs.writeFileSync(file,'fn hello() {}\n');
    git(['add','.']);git(['commit','-qm','base']);
    const base=git(['rev-parse','HEAD']);
    fs.appendFileSync(file,'fn world() {}\n');
    git(['add','.']);git(['commit','-qm','change']);
    const stdout=cp.execFileSync('node',[path.join(__dirname,'architecture-budget.cjs'),
      '--base='+base,'--head=HEAD'],{cwd:root,encoding:'utf8'});
    assert.match(stdout,/Changed owned Rust files: 1/);
    assert.match(stdout,/1 -> 2/);
  } finally {fs.rmSync(root,{recursive:true,force:true});}
});

test('syntax analysis routes production diffs, renames and new files without scanning unrelated sources',()=>{
  const {parseDiff,plan}=require('./rust-syntax-budget.cjs');
  const rows=parseDiff('M\0aquilum-app/core/src/a.rs\0R100\0modules/a/src/old.rs\0modules/a/src/new.rs\0A\0modules/a/src/extra.rs\0D\0modules/a/src/deleted.rs\0M\0aquilum-app/native/src/app/tests/ui.rs\0M\0docs/readme.md\0');
  assert.deepEqual(plan(rows,[]),{inventory:false,changedTool:false,pairs:[
    ['aquilum-app/core/src/a.rs','aquilum-app/core/src/a.rs'],
    ['modules/a/src/old.rs','modules/a/src/new.rs'],
    ['','modules/a/src/extra.rs']
  ]});
  assert.deepEqual(plan(parseDiff('M\0docs/readme.md\0'),[]).pairs,[]);
});
test('syntax analyzer changes trigger inventory; manual inventory and copy semantics are explicit',()=>{
  const {parseDiff,plan}=require('./rust-syntax-budget.cjs');
  const tree=['aquilum-app/core/src/a.rs','modules/a/src/b.rs','modules/a/tests/t.rs','modules/a/src/vendor/x.rs'];
  const rows=parseDiff('A\0.github/tools/rust-syntax-budget/src/main.rs\0');
  assert.deepEqual(plan(rows,tree),{inventory:true,changedTool:true,pairs:[['',tree[0]],['',tree[1]]]});
  assert.equal(plan([],tree,true).inventory,true);
  assert.deepEqual(plan(parseDiff('C100\0modules/a/src/a.rs\0modules/a/src/c.rs\0'),[]).pairs,[['','modules/a/src/c.rs']]);
});

test('mixed analyzer and production edits cannot bypass delta length enforcement',()=>{
  const {parseDiff,executionPlan}=require('./rust-syntax-budget.cjs');
  const p='aquilum-app/core/src/a.rs',q='modules/a/src/b.rs';
  const rows=parseDiff('M\0.github/tools/rust-syntax-budget/src/main.rs\0M\0'+p+'\0');
  assert.deepEqual(executionPlan(rows,[p,q]),{changedTool:true,scans:[
    {mode:'inventory',pairs:[['',p],['',q]]},
    {mode:'delta',pairs:[[p,p]]}
  ]});
  assert.deepEqual(executionPlan(parseDiff('M\0'+p+'\0'),[]),{
    changedTool:false,scans:[{mode:'delta',pairs:[[p,p]]}]
  });
  assert.deepEqual(executionPlan([],[],false).scans,[]);
});
test('failed analyzer writes diagnostic summary before propagating failure',()=>{
  const {publishReport}=require('./rust-syntax-budget.cjs');
  const root=fs.mkdtempSync(path.join(os.tmpdir(),'akula-syntax-summary-'));
  const summary=path.join(root,'summary.md');
  try {
    assert.throws(()=>publishReport({stdout:'Function length gate: HOLD\n',status:1},summary),/exit 1/);
    assert.match(fs.readFileSync(summary,'utf8'),/Function length gate: HOLD/);
    assert.doesNotThrow(()=>publishReport({stdout:'Function length gate: PASS\n',status:0},summary));
    assert.match(fs.readFileSync(summary,'utf8'),/Function length gate: PASS/);
  } finally {fs.rmSync(root,{recursive:true,force:true});}
});
