import assert from 'node:assert/strict';
import {execFileSync,spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {once} from 'node:events';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {test} from 'node:test';

const script=fileURLToPath(new URL('../index.js',import.meta.url));
const binary=process.env.BRANCHSTATE_TEST_BINARY;
const request=(id,method,params)=>({jsonrpc:'2.0',id,method,...(params===undefined ? {} : {params})});
const init=(id,protocolVersion)=>request(id,'initialize',{protocolVersion,capabilities:{},clientInfo:{name:'branchstate-test',version:'1.0.0'}});
const notified={jsonrpc:'2.0',method:'notifications/initialized'};

async function exchange(root, cmds, executable=process.execPath) {
  const proc=spawn(process.execPath,[script,'--binary',executable,'--project-dir',root],
    {stdio:['pipe','pipe','pipe']});
  const lines=createInterface({input:proc.stdout,crlfDelay:Infinity});
  const raw=[];
  lines.on('line',line=>raw.push(line));
  let stderr='';
  proc.stderr.setEncoding('utf8');
  proc.stderr.on('data',x=>stderr+=x);
  const ended=once(proc,'close',{signal:AbortSignal.timeout(15_000)});
  proc.stdin.end(cmds.map(value=>typeof value==='string' ? value : JSON.stringify(value)).join('\n')+'\n');
  try {
    const [status]=await ended;
    assert.equal(status,0,stderr);
    assert.equal(stderr,'');
    return raw.map(line=>JSON.parse(line));
  } finally {
    if (proc.exitCode===null) proc.kill();
  }
}

test('stdio negotiation, ping, bounded framing and read-only catalog', async () => {
  const results=await exchange(tmpdir(),[
    request(1,'tools/list'),
    '%incomplete-json',
    ' '.repeat(70*1024),
    init(2,'2025-06-18'),notified,request(3,'ping'), request(4,'tools/list'),
    request(5,'tools/call',{name:'run_command',arguments:{}}),
    request(6,'tools/call',{name:'branchstate_verify_snapshot',arguments:{name:'this is not an ID'}}),
    request(7,'tools/call',{name:'branchstate_status',arguments:{projectDir:'unrelated'}}),
    request(8,'unexpected'),
  ]);
  const by=id=>results.find(m=>m.id===id);
  assert.equal(by(1).error.code,-32002);
  assert.deepEqual(results.filter(r=>r.id===null).map(r=>r.error.code).sort((a,b)=>a-b),[-32700,-32600]);
  assert.equal(by(2).result.protocolVersion,'2025-06-18');
  assert.deepEqual(by(3).result,{});
  const tools=by(4).result.tools;
  assert.equal(tools.length,13);
  assert.ok(tools.every(t=>t.annotations.readOnlyHint && !t.annotations.destructiveHint));
  assert.ok(tools.every(t=>Object.values(t.inputSchema.properties).every(p=>p.type==='string')));
  assert.deepEqual(tools.find(t=>t.name==='branchstate_recovery_inventory').inputSchema.properties,{});
  assert.deepEqual(tools.find(t=>t.name==='branchstate_verify_project').inputSchema.properties,{});
  assert.equal(tools.some(t=>t.name.includes('rehearse') || t.name.includes('metadata_restore')),false);
  for (const id of [5,6,7]) assert.equal(by(id).error.code,-32602);
  assert.equal(by(8).error.code,-32601);
});

test('unsupported requested version negotiates verified version', async ()=>{
  const [response]=await exchange(tmpdir(),[init(1,'1900-01-01')]);
  assert.equal(response.result.protocolVersion,'2025-11-25');
});

test('stdio MCP reads an actual local Rust engine project', {skip:!binary}, async t => {
  const dir=await mkdtemp(join(tmpdir(),'branchstate-mcp-test-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  await mkdir(join(dir,'uploads'));
  await writeFile(join(dir,'uploads','first.txt'),'fixture');
  await writeFile(join(dir,'branchstate.yml'),JSON.stringify({version:1,project:{name:'mcp-test',environment:'development'},resources:{uploads:{adapter:'local-files',path:'uploads'}}}));
  const cli=(...args)=>JSON.parse(execFileSync(binary,['--project-dir',dir,'--json',...args],{encoding:'utf8'}));
  cli('init');
  cli('snapshot','create','--name','start');
  cli('branch','create','fork','--snapshot','start');
  const initial=cli('status');
  const call=(id,name,args)=>request(id,'tools/call',{name,arguments:args});
  const results=await exchange(dir,[
    init(1,'2025-11-25'),notified,
    call(2,'branchstate_status',{}),
    call(3,'branchstate_inspect_branch',{name:'fork'}),
    call(4,'branchstate_verify_snapshot',{name:'start'}),
    call(5,'branchstate_diff',{before:'start',after:'start'}),
    call(6,'branchstate_verify_snapshot',{name:'missing'}),
    call(7,'branchstate_verify_project',{}),
    call(8,'branchstate_recovery_inventory',{}),
  ],binary);
  const by=id=>results.find(m=>m.id===id).result;
  assert.deepEqual(by(2).structuredContent.data,initial);
  assert.deepEqual(by(3).structuredContent.data.resourceNames,['uploads']);
  assert.doesNotMatch(by(3).content[0].text,/branchstate-mcp-test-/);
  assert.equal(by(4).structuredContent.data.verified,true);
  assert.equal(by(5).isError,undefined);
  assert.equal(by(6).isError,true);
  assert.equal(by(7).structuredContent.data.verified,true);
  assert.equal(by(8).structuredContent.data.owned_directories_present,1);
  assert.equal(by(8).structuredContent.data.changes_made,false);
  assert.doesNotMatch(by(8).content[0].text,/branchstate-mcp-test-/);
  assert.deepEqual(cli('status'),initial);
});

test('official MCP TypeScript SDK interoperates with the real BranchState server', {
  skip:!binary || !process.env.BRANCHSTATE_TEST_MCP_SDK_ROOT
}, async t => {
  const sdkRequire=createRequire(join(process.env.BRANCHSTATE_TEST_MCP_SDK_ROOT,'package.json'));
  const {Client} = sdkRequire('@modelcontextprotocol/sdk/client/index.js');
  const {StdioClientTransport} = sdkRequire('@modelcontextprotocol/sdk/client/stdio.js');
  const dir=await mkdtemp(join(tmpdir(),'branchstate-official-mcp-'));
  t.after(()=>rm(dir,{recursive:true,force:true}));
  await mkdir(join(dir,'uploads'));
  await writeFile(join(dir,'branchstate.yml'),JSON.stringify({version:1,project:{name:'mcp-sdk-test',environment:'development'},resources:{uploads:{adapter:'local-files',path:'uploads'}}}));
  execFileSync(binary,['--project-dir',dir,'init'],{stdio:'pipe'});
  const client=new Client({name:'branchstate-integration-test',version:'1.0.0'});
  const transport=new StdioClientTransport({command:process.execPath,
    args:[script,'--binary',binary,'--project-dir',dir],stderr:'pipe'});
  try {
    await client.connect(transport);
    const tools=await client.listTools();
    assert.equal(tools.tools.length,13);
    assert.equal(tools.tools.find(x=>x.name==='branchstate_status').annotations.readOnlyHint,true);
    const result=await client.callTool({name:'branchstate_status',arguments:{}});
    assert.equal(result.structuredContent.data.active,'main');
    assert.equal(result.structuredContent.data.branches.length,1);
  } finally {
    await client.close();
  }
});
