import {execFileSync,spawn} from 'node:child_process';
import {createRequire} from 'node:module';
import {mkdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {once} from 'node:events';
import assert from 'node:assert/strict';

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.BRANCHSTATE_TEST_PLAYWRIGHT || 'playwright');
const cli = resolve(process.env.BRANCHSTATE_TEST_BINARY || '../../target/debug/branchstate');
const project = await mkdtemp(join(tmpdir(),'branchstate-dashboard-test-'));
let daemon, browser;
const invoke = (...args) => JSON.parse(execFileSync(cli,['--project-dir',project,'--json',...args],{encoding:'utf8'}));
try {
  await mkdir(join(project,'uploads'));
  await writeFile(join(project,'uploads','welcome.txt'),'A local project can be branched.\n');
  await writeFile(join(project,'branchstate.yml'),[
    'version: 1','project:', '  name: northstar-demo', '  environment: development',
    'resources:', '  uploads:', '    adapter: local-files', '    path: uploads',''
  ].join('\n'));
  invoke('init');
  invoke('snapshot','create','--name','baseline');
  invoke('branch','create','prototype','--snapshot','baseline');
  invoke('branch','create','experiment','--snapshot','baseline');
  invoke('checkout','prototype');
  const expected = invoke('status');
  daemon = spawn(cli,['--project-dir',project,'dashboard','--port','0'],{stdio:['ignore','pipe','inherit']});
  const first = await once(daemon.stdout,'data',{signal:AbortSignal.timeout(8000)});
  const url = first[0].toString().trim();
  assert.match(url,/^http:\/\/127\.0\.0\.1:[1-9]\d*$/);
  const payload = await fetch(url + '/api/v1/status').then(r=>r.json());
  assert.equal(payload.project.id,expected.project.id);
  assert.deepEqual(payload.branches,expected.branches);
  assert.deepEqual(payload.archived_branches,[]);
  assert.deepEqual(payload.snapshots,expected.snapshots);
  const rejected = await fetch(url + '/api/v1/status',{method:'POST'});
  assert.equal(rejected.status,405);
  browser = await chromium.launch({
    headless:true,
    ...(process.env.BRANCHSTATE_TEST_CHROMIUM ? {executablePath:process.env.BRANCHSTATE_TEST_CHROMIUM} : {})
  });
  const page = await browser.newPage({viewport:{width:1320,height:890}});
  const errors = [];
  page.on('pageerror',e=>errors.push(e));
  await page.goto(url);
  await page.getByText('Connected',{exact:true}).waitFor();
  await page.locator('.timeline').getByText('baseline',{exact:true}).waitFor();
  assert.equal(await page.locator('#crumb').textContent(),'northstar-demo');
  assert.equal(await page.locator('#active-name').textContent(),'prototype');
  assert.equal(await page.locator('.branch-list > li > ol > li').count(),2);
  assert.equal(await page.locator('.stat strong').nth(0).textContent(),String(expected.branches.length));
  assert.equal(await page.locator('.stat strong').nth(1).textContent(),String(expected.snapshots.length));
  assert.equal(await page.locator('.stat strong').nth(2).textContent(),String(expected.storage.objects));
  if(process.env.BRANCHSTATE_TEST_SCREENSHOT) {
    await page.screenshot({path:process.env.BRANCHSTATE_TEST_SCREENSHOT,fullPage:true});
  }
  const screenshotDir = process.env.BRANCHSTATE_TEST_SCREENSHOTS_DIRECTORY;
  const capture = async (name) => {
    if (!screenshotDir) return;
    await mkdir(screenshotDir,{recursive:true});
    await page.screenshot({path:join(screenshotDir,name + '.png'),fullPage:true});
  };
  await capture('overview');
  const archived = invoke('branch','archive','experiment','--yes');
  assert.equal(archived.archived,true);
  assert.equal(archived.data_retained,true);
  const updated = invoke('status');
  assert.deepEqual(updated.branches.map(b=>b.name),['main','prototype']);
  assert.deepEqual(updated.archived_branches.map(b=>b.name),['experiment']);
  await page.getByRole('button',{name:/refresh/i}).click();
  await page.waitForFunction(()=>document.querySelector('.stat strong')?.textContent==='2');
  for (const [label, heading] of [['Branches','Branch explorer'],['Snapshots','Snapshot timeline'],
    ['Operations','Operation journal'],['Storage','Object storage']]) {
    await page.getByRole('link',{name:label}).click();
    await page.getByRole('heading',{name:heading}).waitFor();
    if (label === 'Branches') {
      const archivedPanel = page.getByRole('heading',{name:'Archived branches'}).locator('../..');
      await archivedPanel.getByText('experiment',{exact:true}).waitFor();
      await archivedPanel.getByText('ARCHIVED',{exact:true}).waitFor();
      await archivedPanel.getByText('From snapshot: baseline',{exact:true}).waitFor();
      await archivedPanel.getByText('Retained generation: ' + updated.archived_branches[0].generation,{exact:true}).waitFor();
      assert.equal(await page.locator('.branch-list').getByText('experiment',{exact:true}).count(),0);
      assert.equal(await archivedPanel.getByRole('button').count(),0);
    }
    if (label === 'Operations') assert.equal(await page.locator('tbody tr').count(),updated.operations.length);
    await capture(label.toLowerCase());
  }
  assert.deepEqual(errors,[]);
  console.log('Rust engine + Chromium passed: real checkpoint, isolated branches, archive refresh, active context, journal, store totals, and read-only HTTP.');
} finally {
  await browser?.close();
  if(daemon && daemon.exitCode === null){daemon.kill(); await once(daemon,'exit',{signal:AbortSignal.timeout(5000)});}
  await rm(project,{recursive:true,force:true});
}
