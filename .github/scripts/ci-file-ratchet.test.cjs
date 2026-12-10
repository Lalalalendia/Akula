'use strict';
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),os=require('node:os'),path=require('node:path'),cp=require('node:child_process');
const ratchet=require('./ci-file-ratchet.cjs');
function fixture(fn){const cwd=fs.mkdtempSync(path.join(os.tmpdir(),'akula-ratchet-'));const git=(...a)=>cp.execFileSync('git',a,{cwd,encoding:'utf8'}).trim();const write=(p,s)=>{const file=path.join(cwd,p);fs.mkdirSync(path.dirname(file),{recursive:true});fs.writeFileSync(file,s)};const commit=()=>{git('add','-A');git('commit','-qm','test');return git('rev-parse','HEAD')};try{git('init','-q');git('config','user.name','CI');git('config','user.email','ci@example.invalid');write('aquilum-app/core/src/old.rs','fn a(){}\n'.repeat(3));const base=commit();fn({cwd,git,write,commit,base})}finally{fs.rmSync(cwd,{recursive:true,force:true})}}
test('existing small production file can grow up to 600 lines; 401 warns',()=>fixture(x=>{
 const p='aquilum-app/core/src/old.rs';
 x.write(p,'fn a(){}\n'.repeat(400));const h400=x.commit();
 assert.deepEqual(ratchet.audit(x.cwd,x.base,h400).warnings,[]);
 x.write(p,'fn a(){}\n'.repeat(401));const h401=x.commit();
 const w=ratchet.audit(x.cwd,h400,h401);
 assert.equal(w.errors.length,0);assert.match(w.warnings.join(' '),/>400/);
 x.write(p,'fn a(){}\n'.repeat(600));const h600=x.commit();
 assert.equal(ratchet.audit(x.cwd,h401,h600).errors.length,0);
 x.write(p,'fn a(){}\n'.repeat(601));
 assert.match(ratchet.audit(x.cwd,h600,x.commit()).errors.join(' '),/SOURCE SIZE.*>600/);
}));
test('over-limit debt cannot grow and shrinking tightens only above the cap',()=>fixture(x=>{
 const p='aquilum-app/core/src/old.rs';
 x.write(p,'fn a(){}\n'.repeat(850));const large=x.commit();
 x.write(p,'fn a(){}\n'.repeat(810));const low=x.commit();
 assert.equal(ratchet.audit(x.cwd,large,low).errors.length,0);
 x.write(p,'fn b(){}\n'.repeat(810));const same=x.commit();
 assert.equal(ratchet.audit(x.cwd,low,same).errors.length,0);
 x.write(p,'fn b(){}\n'.repeat(811));const grow=x.commit();
 assert.match(ratchet.audit(x.cwd,same,grow).errors.join(' '),/SOURCE SIZE/);
 x.write(p,'fn b(){}\n'.repeat(500));const recovered=x.commit();
 assert.equal(ratchet.audit(x.cwd,grow,recovered).errors.length,0);
 x.write(p,'fn b(){}\n'.repeat(550));
 assert.equal(ratchet.audit(x.cwd,recovered,x.commit()).errors.length,0);
}));
test('new production modules obey 400 warning and 600 hard cap',()=>fixture(x=>{
 x.write('aquilum-app/core/src/new.rs','fn a(){}\n'.repeat(600));
 const h=x.commit(),a=ratchet.audit(x.cwd,x.base,h);
 assert.equal(a.errors.length,0);assert.match(a.warnings.join(' '),/>400/);
 x.write('modules/c/src/new.rs','fn a(){}\n'.repeat(601));
 assert.match(ratchet.audit(x.cwd,h,x.commit()).errors.join(' '),/NEW SOURCE.*>600/);
}));
test('test size warning starts at 801 and hard cap at 1001',()=>fixture(x=>{
 const p='aquilum-app/core/tests/regression.rs';
 x.write(p,'fn run(){}\n'.repeat(800));const h800=x.commit();
 assert.deepEqual(ratchet.audit(x.cwd,x.base,h800).warnings,[]);
 x.write(p,'fn run(){}\n'.repeat(801));const h801=x.commit();
 const w=ratchet.audit(x.cwd,h800,h801);
 assert.equal(w.errors.length,0);assert.match(w.warnings.join(' '),/>800/);
 x.write(p,'fn run(){}\n'.repeat(1000));const h1000=x.commit();
 assert.equal(ratchet.audit(x.cwd,h801,h1000).errors.length,0);
 x.write(p,'fn run(){}\n'.repeat(1001));
 assert.match(ratchet.audit(x.cwd,h1000,x.commit()).errors.join(' '),/SOURCE SIZE.*>1000/);
}));
test('test debt is grandfathered only while non-growing',()=>fixture(x=>{
 const p='modules/c/src/regression_tests.rs';
 x.write(p,'fn run(){}\n'.repeat(1200));const b=x.commit();
 x.write(p,'fn run(){}\n'.repeat(1199));const s=x.commit();
 assert.equal(ratchet.audit(x.cwd,b,s).errors.length,0);
 x.write(p,'fn run(){}\n'.repeat(1200));
 assert.match(ratchet.audit(x.cwd,s,x.commit()).errors.join(' '),/SOURCE SIZE.*>1000/);
}));
test('size coverage includes owned app and nested module crates, not generated fixtures',()=>{
 for(const p of ['aquilum-app/core/src/a.rs','aquilum-app/host-broker-lab/src/main.rs',
   'modules/music/wasapi-lab/src/lib.rs'])assert.equal(ratchet.sizeKind(p),'production',p);
 for(const p of ['aquilum-app/native/src/app/tests/perf/worker_router.rs',
   'aquilum-app/core/src/sync/fault_tests.rs','modules/music/storage-lab/tests/external.rs',
   'modules/a/src/test_contract.rs','modules/a/src/tests.rs'])assert.equal(ratchet.sizeKind(p),'test',p);
 for(const p of ['aquilum-app/native/src/vendor/x.rs','modules/a/src/generated/x.rs',
   'modules/a/src/fixtures/x.rs','modules/a/src/probes/x.rs','modules/a/src/x_generated.rs',
   'other/src/lib.rs'])assert.equal(ratchet.sizeKind(p),null,p);
});
test('new broad workflow subscription refused',()=>fixture(x=>{x.write('.github/workflows/new.yml',"on:\n  pull_request:\n    paths:\n      - 'aquilum-app/core/src/**'\n");assert.match(ratchet.audit(x.cwd,x.base,x.commit()).errors.join(' '),/FANOUT GROWTH/)}));
test('new global PR workflow refused',()=>fixture(x=>{x.write('.github/workflows/global.yml','on:\n  pull_request:\n');assert.match(ratchet.audit(x.cwd,x.base,x.commit()).errors.join(' '),/NEW GLOBAL/)}));
test('negative ordered path rule removes ownership',()=>{const p=ratchet.parse("on:\n  pull_request:\n    paths:\n      - 'src/**'\n      - '!src/skip.rs'\n");assert.equal(ratchet.matches(p,'src/foo.rs'),true);assert.equal(ratchet.matches(p,'src/skip.rs'),false)});
test('new leaf over six checks is refused',()=>fixture(x=>{x.write('modules/c/src/file.rs','fn a(){}\n');for(let i=0;i<7;i++)x.write('.github/workflows/lab'+i+'.yml',"on:\n  pull_request:\n    paths:\n      - 'modules/c/src/**'\n");assert.match(ratchet.audit(x.cwd,x.base,x.commit()).errors.join(' '),/NEW FANOUT/)}));

test('double-star slash matches same-level files',()=>{
 const policy=ratchet.parse("on:\n  pull_request:\n    paths:\n      - 'src/**/file?.rs'\n");
 assert.equal(ratchet.matches(policy,'src/file1.rs'),true);
 assert.equal(ratchet.matches(policy,'src/sub/file2.rs'),true);
 assert.equal(ratchet.matches(policy,'other/file1.rs'),false);
});
test('paths-ignore and inline unfiltered PR work',()=>{
 const ignore=ratchet.parse("on:\n  pull_request:\n    paths-ignore:\n      - 'docs/**'\n");
 assert.equal(ratchet.matches(ignore,'src/actual.rs'),true);
 assert.equal(ratchet.matches(ignore,'docs/readme.md'),false);
 assert.equal(ratchet.parse("on: [push, pull_request]\n").t,'global');
 assert.equal(ratchet.parse("on:\n  pull_request:\n    branches: [main]\n").t,'global');
 assert.throws(()=>ratchet.parse("on:\n  pull_request:\n    paths: []\n"),/Missing PR paths/);
});
test('workflow-only broadened paths-ignore fails closed',()=>fixture(x=>{
 x.write('.github/workflows/lab.yml',"on:\n  pull_request:\n    paths-ignore:\n      - 'docs/**'\n");
 const head=x.commit();
 assert.match(ratchet.audit(x.cwd,x.base,head).errors.join(' '),/FANOUT GROWTH/);
}));
test('removing a conditional subscription is permitted',()=>fixture(x=>{
 x.write('.github/workflows/lab.yml',"on:\n  pull_request:\n    paths:\n      - 'aquilum-app/core/src/**'\n");
 const mid=x.commit();
 fs.unlinkSync(path.join(x.cwd,'.github/workflows/lab.yml'));
 const head=x.commit();
 assert.equal(ratchet.audit(x.cwd,mid,head).errors.length,0);
}));
test('replacement workflow cannot silently acquire previous consumer',()=>fixture(x=>{
 x.write('.github/workflows/old.yml',"on:\n  pull_request:\n    paths:\n      - 'aquilum-app/core/src/**'\n");
 const baseline=x.commit();
 fs.unlinkSync(path.join(x.cwd,'.github/workflows/old.yml'));
 x.write('.github/workflows/other.yml',"on:\n  pull_request:\n    paths:\n      - 'aquilum-app/core/src/**'\n");
 const head=x.commit();
 assert.match(ratchet.audit(x.cwd,baseline,head).errors.join(' '),/NEW WORKFLOW CONSUMER/);
}));
test('renamed over-cap Rust file may not increase its line count',()=>fixture(x=>{
 const before='aquilum-app/core/src/old.rs',after='aquilum-app/core/src/moved.rs';
 x.write(before,'fn a(){}\n'.repeat(850));const base=x.commit();
 fs.renameSync(path.join(x.cwd,before),path.join(x.cwd,after));
 x.write(after,'fn a(){}\n'.repeat(851));
 assert.match(ratchet.audit(x.cwd,base,x.commit()).errors.join(' '),/SOURCE SIZE/);
}));
test('small renamed Rust file may grow within cap',()=>fixture(x=>{
 const before='aquilum-app/core/src/old.rs',after='aquilum-app/core/src/moved.rs';
 fs.renameSync(path.join(x.cwd,before),path.join(x.cwd,after));
 x.write(after,'fn a(){}\n'.repeat(4));
 assert.equal(ratchet.audit(x.cwd,x.base,x.commit()).errors.length,0);
}));
test('moving an oversized test into production cannot inherit the test allowance',()=>fixture(x=>{
 const before='aquilum-app/core/tests/old.rs',after='aquilum-app/core/src/moved.rs';
 x.write(before,'fn a(){}\n'.repeat(900));const base=x.commit();
 fs.renameSync(path.join(x.cwd,before),path.join(x.cwd,after));
 assert.match(ratchet.audit(x.cwd,base,x.commit()).errors.join(' '),/NEW SOURCE.*>600/);
}));
test('generated or fixture Rust files remain exempt from size budgets',()=>fixture(x=>{
 x.write('modules/a/src/generated/large.rs','fn run(){}\n'.repeat(1100));
 x.write('aquilum-app/core/src/fixtures/large.rs','fn run(){}\n'.repeat(1100));
 assert.equal(ratchet.audit(x.cwd,x.base,x.commit()).errors.length,0);
}));


test('Vello profiling workflows do not fan out on generic renderer/pass or DXGI edits',()=>{
  const names=[
    'native-damage-profile.yml','native-vello-single-region-gate.yml',
    'native-vello-natural-stages.yml','native-vello-dual-route.yml',
    'native-vello-worker-crossover.yml','native-vello-single-region-rss.yml',
    'native-vello-release-profile.yml'
  ];
  const entries=names.map(n=>{
    const body=fs.readFileSync(path.join(__dirname,'../workflows',n),'utf8');
    assert.match(body,/^  workflow_dispatch:\s*$/m,'manual profiler preserved: '+n);
    return [n,ratchet.parse(body)];
  });
  const consumers=p=>entries.filter(([,policy])=>ratchet.matches(policy,p)).map(([name])=>name);
  for(const [name,policy] of entries)assert.equal(ratchet.matches(policy,'.github/workflows/'+name),true,
    'changed diagnostic workflows still self-test: '+name);
  for(const source of [
    'aquilum-app/native/src/render/renderer/pass.rs',
    'aquilum-app/native/src/output/dxgi.rs',
    'aquilum-app/native/src/output/transfer.rs',
    'aquilum-app/native/src/render/scroll.rs'
  ])assert.deepEqual(consumers(source),[],'unrelated perf fanout on '+source);
  assert.deepEqual(consumers('aquilum-app/native/src/render/damage/mod.rs'),['native-damage-profile.yml']);
  assert.deepEqual(consumers('aquilum-app/native/src/render/renderer/mod.rs'),['native-vello-single-region-gate.yml']);
  assert.deepEqual(consumers('aquilum-app/native/src/app/tests/perf/worker_router.rs'),
    ['native-vello-single-region-gate.yml','native-vello-dual-route.yml','native-vello-single-region-rss.yml']);
  assert.deepEqual(consumers('aquilum-app/native/src/app/tests/perf/vello_release.rs'),['native-vello-release-profile.yml']);
  const gate=fs.readFileSync(path.join(__dirname,'../workflows/app-checks.yml'),'utf8');
  assert.match(gate,/name: Native frame fidelity/);
  assert.match(gate,/needs: \[classify, required-tests, native-frames, shared-labs, music-windows\]/);
});


test('File Gate stage profiler is optional for source edits; protected File Gate tests remain',()=>{
  const filename='filegate-history-stage-profile.yml';
  const body=fs.readFileSync(path.join(__dirname,'../workflows',filename),'utf8');
  const policy=ratchet.parse(body);
  assert.match(body,/^  workflow_dispatch:\s*$/m,'manual performance profiling must remain available');
  assert.equal(require('./ci-pr-concurrency.cjs').policyErrors(body,'.github/workflows/'+filename).length,0,
    'PR events must isolate and cancel only their own superseded commits');
  assert.equal(ratchet.matches(policy,'.github/workflows/'+filename),true,
    'editing the profiler itself must still test it');
  for(const source of [
    'aquilum-app/core/src/files/document.rs',
    'aquilum-app/core/src/files/gate/write.rs',
    'aquilum-app/core/src/history/service.rs',
    'aquilum-app/core/src/history/store.rs'
  ])assert.equal(ratchet.matches(policy,source),false,
    'expensive diagnostics must not start on ordinary production edits: '+source);
  const guarded=fs.readFileSync(path.join(__dirname,'../workflows/sync-guarded-transaction.yml'),'utf8');
  const native=fs.readFileSync(path.join(__dirname,'../workflows/sync-native-positive-host.yml'),'utf8');
  const write='aquilum-app/core/src/files/gate/write.rs';
  assert.equal(ratchet.matches(ratchet.parse(guarded),write),true,
    'real Linux/Windows guarded-write acceptance must remain subscribed');
  assert.equal(ratchet.matches(ratchet.parse(native),write),true,
    'real Linux/Windows installed-host custody acceptance must remain subscribed');
});


test('optional history and file snapshot performance workflows never subscribe to protected production files',()=>{
  const names=['file-snapshot-perf.yml','history-unused-hash-ab.yml'];
  const production=[
    'aquilum-app/core/src/files/document.rs',
    'aquilum-app/core/src/files/gate/write.rs',
    'aquilum-app/core/src/history/service.rs',
    'aquilum-app/core/src/history/store.rs'
  ];
  const policyErrors=require('./ci-pr-concurrency.cjs').policyErrors;
  for(const name of names){
    const pathToWorkflow='.github/workflows/'+name;
    const body=fs.readFileSync(path.join(__dirname,'../workflows',name),'utf8');
    const policy=ratchet.parse(body);
    assert.equal(ratchet.matches(policy,pathToWorkflow),true,'self-edit runs profile: '+name);
    for(const file of production)assert.equal(ratchet.matches(policy,file),false,
      'production change must not start optional performance workflow '+name+': '+file);
    assert.match(body,/^  workflow_dispatch:\s*$/m,'manual opt-in remains: '+name);
    assert.deepEqual(policyErrors(body,pathToWorkflow),[],'only superseded PR profile may cancel: '+name);
  }
  const history=fs.readFileSync(path.join(__dirname,'../workflows/history-unused-hash-ab.yml'),'utf8');
  for(const input of ['baseline_sha','candidate_sha']){
    assert.ok(history.includes('      '+input+':'),'explicit pinned manual comparison SHA: '+input);
  }
  assert.ok(history.includes('github.event.pull_request.base.sha || inputs.baseline_sha'),
    'PR and manually selected baseline are immutable');
  assert.ok(history.includes('github.event.pull_request.head.sha || inputs.candidate_sha'),
    'PR and manually selected candidate are immutable');
  assert.ok(history.includes('Validate immutable A/B commit identities'));
  assert.ok(history.includes('[[ "$BASE_SHA" =~ ^[0-9a-f]{40}$ ]]'));
  assert.ok(history.includes('[[ "$CANDIDATE_SHA" =~ ^[0-9a-f]{40}$ ]]'));
  assert.doesNotMatch(history,/ref: \u0024\{\{ github.event.pull_request.base.ref \}\}/,
    'mutable baseline branch name is forbidden');
  const scope=require('./ci-rust-scope.cjs');
  for(const file of production)assert.equal(scope.classify([file]),'workspace',
    'all Core/OS security checks must remain eligible for production changes: '+file);
  const gate=fs.readFileSync(path.join(__dirname,'../workflows/app-checks.yml'),'utf8');
  assert.match(gate,/Run full Rust workspace and sync-engine tests/);
});


test('index worker performance comparisons remain opt-in without losing required watcher tests',()=>{
  const owners=['index-watcher-batch-perf.yml','index-worker-idle-perf.yml'];
  const production=[
    'aquilum-app/core/src/search/worker.rs',
    'aquilum-app/core/src/search/worker_idle_tests.rs',
  ];
  const concurrency=require('./ci-pr-concurrency.cjs');
  for(const owner of owners){
    const file='.github/workflows/'+owner;
    const body=fs.readFileSync(path.join(__dirname,'../workflows',owner),'utf8');
    const policy=ratchet.parse(body);
    for(const path of production)assert.equal(ratchet.matches(policy,path),false,
      'source-only changes cannot schedule optional release benchmarks '+owner+' '+path);
    assert.equal(ratchet.matches(policy,file),true,
      'changing the profiler definition must still exercise it: '+owner);
    assert.match(body,/^  workflow_dispatch:\s*$/m,'manual benchmarking must be available');
    assert.deepEqual(concurrency.policyErrors(body,file),[],
      'manual executions must not cancel each other');
  }
  const core=fs.readFileSync(path.join(__dirname,'../../aquilum-app/core/src/search/worker.rs'),'utf8');
  const idle=fs.readFileSync(path.join(__dirname,'../../aquilum-app/core/src/search/worker_idle_tests.rs'),'utf8');
  assert.match(core,/#\[test\]\s+fn watcher_batch_deduplicates_paths/);
  assert.match(core,/#\[test\]\s+fn watcher_batch_without_rescan/);
  assert.match(idle,/#\[test\]\s+fn quiet_window_retains_rescan/);
  assert.match(idle,/#\[test\]\s+fn quiet_window_is_strictly_smaller/);
  assert.match(idle,/#\[test\]\s+fn recently_completed_batch/);
  const app=fs.readFileSync(path.join(__dirname,'../workflows/app-checks.yml'),'utf8');
  assert.match(app,/Run full Rust workspace and sync-engine tests/);
  assert.match(app,/cargo test --workspace --locked/);
  assert.equal(require('./ci-rust-scope.cjs').classify(production),'workspace',
    'Core watcher edits must retain required workspace tests');
});

// The actual exact-tree proof (including tampered and partial replacements) is
// exercised in ci-pr-concurrency.test.cjs. These are the consumer-level rules.
test('only verified native LANG transfer can retain a previous consumer',()=>{
 const f=ratchet.approvedNativeConsumerTransfer;
 const target='.github/workflows/akula-language-native-ui.yml';
 const annotation='.github/workflows/akula-language-annotation-rebind-native-ui.yml';
 const cards='.github/workflows/akula-language-flashcards-native-ui.yml';
 assert.equal(f([annotation],[target],true),true);
 assert.equal(f([cards],[target],true),true);
 assert.equal(f([annotation],[target],false),false);
 assert.equal(f(['.github/workflows/other.yml'],[target],true),false);
 assert.equal(f([annotation],['.github/workflows/other.yml'],true),false);
 assert.equal(f([annotation],[target,'.github/workflows/other.yml'],true),false);
 assert.equal(f([],[target],true),false);
});
test('native LANG path names alone cannot authorize consumer transfer',()=>fixture(x=>{
 const old='.github/workflows/akula-language-annotation-rebind-native-ui.yml';
 const cards='.github/workflows/akula-language-flashcards-native-ui.yml';
 const target='.github/workflows/akula-language-native-ui.yml';
 const p='aquilum-app/core/src/old.rs';
 const body="on:\n  pull_request:\n    paths:\n      - '"+p+"'\n";
 x.write(old,body);x.write(cards,body.replace(p,'docs/other.md'));x.write(target,body.replace(p,'docs/old.md'));
 const baseline=x.commit();
 fs.unlinkSync(path.join(x.cwd,old));fs.unlinkSync(path.join(x.cwd,cards));x.write(target,body);
 const h=x.commit();
 assert.match(ratchet.audit(x.cwd,baseline,h).errors.join(' '),/NEW WORKFLOW CONSUMER/);
}));

test('full file-size inventory reads committed bytes, preserves caps and is observational',()=>fixture(x=>{
 const production='aquilum-app/core/src/old.rs';
 const testFile='modules/c/src/regression_tests.rs';
 x.write(production,'fn a(){}\n'.repeat(601));
 x.write(testFile,'fn run(){}\r\n'.repeat(1001));
 x.write('modules/c/src/at_cap.rs','fn a(){}\n'.repeat(600));
 x.write('modules/c/tests/at_cap.rs','fn a(){}\n'.repeat(1000));
 x.write('modules/c/src/generated/excluded.rs','fn a(){}\n'.repeat(1200));
 const head=x.commit();
 x.write(production,'fn changed(){}\n');
 const inv=ratchet.sizeInventory(x.cwd,head);
 assert.deepEqual(inv.totals,{
   production:{files:2,lines:1201,aboveWarning:2,aboveCap:1},
   test:{files:2,lines:2001,aboveWarning:2,aboveCap:1}
 });
 assert.deepEqual(inv.oversized,[
   {file:production,kind:'production',lines:601,max:600},
   {file:testFile,kind:'test',lines:1001,max:1000}
 ]);
 const report=ratchet.renderSizeInventory(inv);
 assert.match(report,/production \| 2 \| 1201 \| 2 \| 1 \| 400 \/ 600/);
 assert.match(report,/test \| 2 \| 2001 \| 2 \| 1 \| 800 \/ 1000/);
 assert.match(report,/Existing over-cap files are inventory findings/);
 assert.deepEqual(ratchet.audit(x.cwd,head,head).errors,[]);
}));
test('full file-size inventory sorts by excess and then path',()=>fixture(x=>{
 x.write('modules/a/src/short.rs','//\n'.repeat(602));
 x.write('modules/a/src/larger.rs','//\n'.repeat(850));
 x.write('modules/a/src/large_tests.rs','//\n'.repeat(1003));
 const inv=ratchet.sizeInventory(x.cwd,x.commit());
 assert.deepEqual(inv.oversized.map(r=>r.file),[
   'modules/a/src/larger.rs','modules/a/src/large_tests.rs','modules/a/src/short.rs'
 ]);
}));
