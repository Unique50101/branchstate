import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';

// Playwright is a developer test tool, not a dashboard dependency.
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.BRANCHSTATE_TEST_PLAYWRIGHT || 'playwright');
const epoch = 1_780_001_400;
const demo = {
  project: {name:'<mark>Test fixture only</mark>',id:'fixture-project'}, active:'preview',
  branches: [
    {name:'main',id:'b1',parent:null,source_snapshot:null,generation:'g1'},
    {name:'preview',id:'b2',parent:'main',source_snapshot:'s1',generation:'g2'}
  ],
  snapshots: [{name:'before-change',id:'s1',branch:'main',created:epoch,consistency:'per-resource',files:3,bytes:2048}],
  operations: [{id:'o1',kind:'restore',target:'preview',status:'interrupted',started:epoch}],
  storage: {objects:4,stored_bytes:3072},
};
let state = 'ready';
let requests = 0;
const routes = {'/':'index.html','/app.js':'app.js','/style.css':'style.css'};
const types = {'/':'text/html','/app.js':'text/javascript','/style.css':'text/css'};
const files = Object.fromEntries(await Promise.all(Object.entries(routes).map(async ([path, name]) => [
  path,await readFile(new URL('../dist/' + name, import.meta.url))
])));
const server = createServer((req,res) => {
  if (req.url === '/api/v1/status') {
    requests++;
    res.writeHead(state === 'error' ? 503 : 200, {'content-type':'application/json'});
    const payload = state === 'malformed' ? {unexpected:true}
      : state === 'empty-archive' ? {...demo,archived_branches:[]} : demo;
    return res.end(JSON.stringify(payload));
  }
  if (Object.hasOwn(routes, req.url)) {
    res.writeHead(200,{'content-type': types[req.url]});
    return res.end(files[req.url]);
  }
  res.writeHead(404).end();
});
await new Promise(resolve => server.listen(0,'127.0.0.1',resolve));
let browser;
try {
  browser = await chromium.launch({
    headless:true,
    ...(process.env.BRANCHSTATE_TEST_CHROMIUM ? {executablePath:process.env.BRANCHSTATE_TEST_CHROMIUM} : {})
  });
  const base = 'http://127.0.0.1:' + server.address().port;
  const page = await browser.newPage({viewport:{width:1280,height:800}});
  const errors = [];
  page.on('pageerror', error => errors.push(error));
  await page.goto(base);
  await page.getByText('Connected',{exact:true}).waitFor();
  assert.equal(await page.locator('#crumb').textContent(), demo.project.name);
  assert.equal(await page.locator('mark').count(), 0, 'status string is rendered literally');
  assert.equal(await page.locator('#active-name').textContent(), 'preview');
  await page.getByRole('link',{name:'Branches'}).click();
  await page.getByRole('heading',{name:'Branch explorer'}).waitFor();
  assert.equal(await page.locator('.branch-list > li > ol').count(), 1, 'child branch is nested');
  await page.getByText('Generation: g2',{exact:true}).waitFor();
  await page.getByText('This engine does not report archived branches.',{exact:true}).waitFor();
  state = 'empty-archive';
  await page.getByRole('button',{name:/refresh/i}).click();
  await page.getByText('No archived branches.',{exact:true}).waitFor();
  await page.getByRole('link',{name:'Snapshots'}).click();
  await page.getByText('before-change',{exact:true}).waitFor();
  await page.getByText('main · per resource · 3 files · 2 KiB',{exact:true}).waitFor();
  await page.getByRole('link',{name:'Operations'}).click();
  await page.getByText('interrupted',{exact:true}).waitFor();
  await page.getByRole('link',{name:'Storage'}).click();
  await page.getByText('3 KiB',{exact:true}).waitFor();
  state = 'error';
  await page.getByRole('button',{name:/refresh/i}).click();
  await page.getByText('Connection lost. Showing the last loaded data.',{exact:true}).waitFor();
  assert.equal(await page.getByText('3 KiB',{exact:true}).count(),1,'last loaded data remains visible');
  state = 'malformed';
  const cold = await browser.newPage({viewport:{width:375,height:780}});
  await cold.goto(base);
  await cold.getByText('Disconnected',{exact:true}).waitFor();
  assert.equal(await cold.locator('#section-content').isVisible(),false);
  state = 'ready';
  await cold.getByRole('button',{name:/refresh/i}).click();
  await cold.getByText('Connected',{exact:true}).waitFor();
  assert.equal(await cold.evaluate(() => document.documentElement.scrollWidth),375,'mobile layout does not overflow');
  assert.deepEqual(errors,[]);
  assert.ok(requests >= 4);
  if (process.env.BRANCHSTATE_TEST_SCREENSHOT) {
    // Private visual check against the fixture only, never a product-evidence screenshot.
    await page.getByRole('link', {name:'Overview'}).click();
    await page.getByRole('button',{name:/refresh/i}).click();
    await page.getByText('Connected',{exact:true}).waitFor();
    await page.screenshot({path:process.env.BRANCHSTATE_TEST_SCREENSHOT,fullPage:true});
  }
  console.log('Chromium passed: API, graph, snapshots, journal, storage, literal labels, archive compatibility and empty state, error recovery, mobile.');
} finally {
  await browser?.close();
  await new Promise(resolve => server.close(resolve));
}
