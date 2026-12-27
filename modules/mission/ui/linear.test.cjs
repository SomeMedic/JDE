'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {parse, prepare} = require('./linear.js');
const board = () => ({
  schema:1, name:'Mission', prefix:'JDE', nextId:17,
  activeSprint:1, sprints:[{id:1,name:'Current',closed:false,goal:'',start:'2026-02-01',end:'2026-02-14'}],
  tasks:[], labels:[{id:9,name:'Bug',color:'#abc123'}], activity:[],
});

test('BOM, escaped quotes, padded cells, multiline descriptions, and final empty fields', () => {
  const csv = '\uFEFF\r\n ID , Title , Description ,Project\r\n A-1 , "Hello, ""Ada""" , "a\r\nb",\r\n\r\nA-2, Test ,," P "';
  assert.deepEqual(parse(csv), [
    ['ID','Title','Description','Project'],
    ['A-1','Hello, "Ada"','a\r\nb',''],
    ['A-2','Test','',' P '],
  ]);
  assert.deepEqual(parse('"Title"\t"Description"\rA\t"a\tb"\rB\t'), [['Title','Description'],['A','a\tb'],['B','']]);
  assert.deepEqual(parse('Title;Status\nPlan;Backlog\n'), [['Title','Status'],['Plan','Backlog']]);
});

test('malformed and incomplete input is rejected before any writes', () => {
  const state = board();
  const before = JSON.stringify(state);
  for (const csv of [
    '', 'Title', 'ID\nABC', 'Title,Title\nA,B', 'title,issue Title\nA,B',
    'Title,Status\nA', 'Title\nA,B', 'Title\n""\n', 'ID,Title\nA-1,',
    'Title\n"unterminated', 'Title\n"A"oops', 'Title\nun"quoted',
    'Title\n"bad\ntitle"', 'Title\nbad\x00title', 'Title\nbad\uD800',
    'Title\n'+'Ж'.repeat(257), 'Title,Description\nA,'+'界'.repeat(22000),
    'Title\n'+ 'a\n'.repeat(10001),
  ]) assert.throws(() => prepare(state,csv));
  assert.equal(JSON.stringify(state),before);
  assert.throws(() => prepare(state,'ID\n42',(_,ru)=>ru), /Нужен столбец Title/);
});

test('common Linear columns map into new independent issues and preserve existing work', () => {
  const state = board();
  const first = prepare(state,'ID,Title,Status\nOPS-1,Current,Backlog').next;
  const snapshot = JSON.stringify(first);
  const result = prepare(first, [
    'ID,Team,Title,Description,Status,Estimate,Priority,Assignee,Labels,Due Date,Cycle Name,Parent issue',
    'OPS-2,Ops,Fix,Notes,In Progress,3,High,Sam,"BUG, fix, Fix",2028-02-29,Alpha,OPS-1',
    'OPS-3,Ops,Test,,In Review,1,Medium,Alex,fix,,Alpha,OPS-2',
  ].join('\n'));
  const {next,added,labels} = result;
  assert.equal(added,2);
  assert.equal(labels,1);
  assert.equal(next.nextId,20);
  assert.equal(JSON.stringify(first),snapshot);
  assert.deepEqual(next.tasks[0],first.tasks[0]);
  assert.deepEqual(next.sprints,state.sprints);
  assert.deepEqual(next.activity,state.activity);
  assert.equal(next.activeSprint,1);
  assert.deepEqual(next.labels[0],state.labels[0]);
  const a = next.tasks[1], b = next.tasks[2];
  assert.equal(a.id,18);
  assert.equal(a.status,'doing');
  assert.equal(a.priority,3);
  assert.equal(a.due,'2028-02-29');
  assert.equal(a.estimate,3);
  assert.equal(a.sprint,0);
  assert.deepEqual(a.labels,[9,10]);
  assert.match(a.description,/^Linear ID: OPS-2\n\nNotes/);
  for (const text of ['Team: Ops','Assignee: Sam','Cycle Name: Alpha','Parent issue: OPS-1'])
    assert.ok(a.description.includes(text));
  assert.equal(b.status,'review');
  assert.equal(b.priority,2);
  assert.deepEqual(b.labels,[10]);
  assert.notEqual(a.files,b.files);
});

test('priorities, completion dates and archive state obey the Mission schema', () => {
  const rows = [
    'Identifier,Title,State,Priority,Created,Completed,Updated,Archived',
    'ENG-1,One,Done,1,2023-01-01,2023-03-01T12:34:56Z,2023-03-02,2023-04-01',
    'ENG-2,Two,Canceled,2,,,,',
    'ENG-3,Three,To Do,3,,,,',
    'ENG-4,Four,Completed,4,,,,',
    'ENG-5,Five,Started,0,,,,',
  ];
  const result = prepare(board(),rows.join('\n'));
  const tasks = result.next.tasks;
  assert.deepEqual(tasks.map(x => x.priority),[4,3,2,1,0]);
  assert.deepEqual(tasks.map(x => x.status),['done','canceled','todo','done','doing']);
  assert.equal(tasks[0].completed,Date.parse('2023-03-01T12:34:56Z') / 1000);
  assert.equal(result.archived,1);
  assert.equal(tasks[0].archived,true);
  for (const task of tasks) {
    assert.ok(task.created > 0 && task.updated >= task.created);
    if (task.status === 'done') assert.ok(task.completed >= task.created && task.completed <= task.updated);
    else assert.equal(task.completed,0);
  }
});

test('duplicate source IDs are skipped in an export and on repeat import, unkeyed rows are reported', () => {
  const csv = 'ID,Title,Labels\nOPS-1,First,Feature\nops-1,Changed,Other\n,Unkeyed,';
  const result = prepare(board(),csv);
  assert.equal(result.added,2);
  assert.equal(result.labels,1);
  assert.equal(result.warnings.duplicates,1);
  assert.equal(result.warnings.unkeyed,1);
  const again = prepare(result.next,'ID,Title,Labels\nOPS-1,Changed,Other');
  assert.deepEqual(again.next,result.next);
  assert.equal(again.added,0);
  assert.equal(again.labels,0);
  assert.equal(again.warnings.duplicates,1);
});

test('unknown fields, paths, branch names, links and spreadsheet formulae remain inert text', () => {
  const result = prepare(board(), [
    'Title\tDescription\tFiles\tBranch\tCommits\t__proto__\tStatus\tPriority\tDue Date\tEstimate',
    '<b>Task</b>\t=SUM(1,2)\t../example.txt\tmain\tcafebabe\tvalue\tCustom\tFoo\t2027-02-29\tXL',
  ].join('\n'));
  const task = result.next.tasks[0];
  assert.equal(task.title,'<b>Task</b>');
  assert.equal(result.preview[0].title,task.title);
  assert.equal(task.status,'todo');
  assert.equal(task.priority,0);
  assert.equal(task.due,'');
  assert.equal(task.estimate,0);
  assert.deepEqual(task.files,[]);
  assert.deepEqual(task.commits,[]);
  assert.equal(task.branch,'');
  for (const text of ['=SUM(1,2)','Files: ../example.txt','Branch: main','Commits: cafebabe','__proto__: value',
                      'Status: Custom','Priority: Foo','Due Date: 2027-02-29','Estimate: XL'])
    assert.ok(task.description.includes(text));
  for (const key of ['status','priority','dates','estimate']) assert.equal(result.warnings[key],1);
});

test('label limits keep overflow as text, reuse matching labels and avoid partial state changes', () => {
  const state = board();
  const names = Array.from({length:65},(_,i)=>'tag'+i).join(',');
  const result = prepare(state, 'Title\tLabels\nTask\t'+names);
  assert.equal(result.next.tasks[0].labels.length,64);
  assert.equal(result.warnings.labels,1);
  assert.ok(result.next.tasks[0].description.includes(names));
  assert.equal(state.labels.length,1);
  state.labels = Array.from({length:256},(_,i)=>({id:i+1,name:'tag'+i,color:'#bbeecc'}));
  const full = prepare(state,'Title,Labels\nTask,"TAG0,new"');
  assert.equal(full.next.labels.length,256);
  assert.deepEqual(full.next.tasks[0].labels,[1]);
  assert.equal(full.warnings.labels,1);
});

test('size limits apply to both the input and merged state, and IDs cannot overflow', () => {
  const state = board();
  assert.throws(() => prepare(state,'Title\n'+'界'.repeat(2800000)), /8 MiB/);
  const big = 'Title,Description\n'+('A,'+'x'.repeat(65000)+'\n').repeat(128);
  const existing = prepare(state,big).next;
  assert.throws(() => prepare(existing,'Title,Description\nA,'+'y'.repeat(65000)), /8 MiB/);
  assert.throws(() => prepare({...state,nextId:Number.MAX_SAFE_INTEGER},'Title\nSafe'));
});
