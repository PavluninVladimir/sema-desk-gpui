import test from 'node:test';
import assert from 'node:assert/strict';
import {BpmnModdle} from 'bpmn-moddle';
import {expandCalls} from './bpmn-expand.mjs';

function processXML(...calls){
  const chain=['start',...calls.map((_,i)=>'action'+i),'end'];
  return `<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" targetNamespace="urn:sema">
    <process id="Process">
    <startEvent id="start"/>
    ${calls.map((key,i)=>key?'<callActivity id="action'+i+'" calledElement="'+key+'"/>':'<task id="action'+i+'" name="Тест"/>').join('')}
    <endEvent id="end"/>
    ${chain.slice(1).map((id,i)=>'<sequenceFlow id="f'+i+'" sourceRef="'+chain[i]+'" targetRef="'+id+'"/>').join('')}
    </process></definitions>`;
}
const a='sema_a_Process',b='sema_b_Process';
const item=(key,...calls)=>({key,xml:processXML(...calls)});
async function parse(xml){
  const {rootElement,warnings}=await new BpmnModdle().fromXML(xml);
  assert.deepEqual(warnings,[]);
  return {nodes:rootElement.rootElements[0].flowElements,di:rootElement.diagrams[0].plane.planeElement};
}

test('Вызов раскрывается с обычным стартом и внешними связями, исходник не меняется',async()=>{
  const child=item(a,null);
  const input=processXML(a);
  const xml=await expandCalls(input,[child]);
  const {nodes,di}=await parse(xml);
  assert.equal(child.xml,processXML(null));
  assert.doesNotMatch(xml,/calledElement|callActivity/);
  const sub=nodes.find(n=>n.id==='action0');
  assert.equal(sub.$type,'bpmn:SubProcess');
  assert.equal(nodes.find(n=>n.id==='f0').targetRef,sub);
  assert.equal(nodes.find(n=>n.id==='f1').sourceRef,sub);
  const shape=di.find(d=>d.bpmnElement===sub);
  assert.ok(shape.isExpanded);
  assert.equal(sub.flowElements.length,5);
  for(const node of sub.flowElements){
    const graphic=di.find(d=>d.bpmnElement===node);
    assert.ok(graphic);
    if(graphic.bounds){
      const {x,y,width,height}=graphic.bounds;
      assert.ok(x>=shape.bounds.x&&x+width<=shape.bounds.x+shape.bounds.width);
      assert.ok(y>=shape.bounds.y&&y+height<=shape.bounds.y+shape.bounds.height);
    }else{
      assert.ok(sub.flowElements.includes(node.sourceRef)&&sub.flowElements.includes(node.targetRef));
    }
  }
});
test('Повторные вызовы и вложенные вызовы имеют независимые идентификаторы',async()=>{
  const xml=await expandCalls(processXML(a,a),[item(a,b),item(b,null)]);
  const {nodes,di}=await parse(xml);
  const subs=nodes.filter(n=>n.$type==='bpmn:SubProcess');
  assert.equal(subs.length,2);
  assert.equal(di.length,27);
  assert.equal(new Set(di.map(d=>d.bpmnElement.id)).size,di.length);
  for(const sub of subs)assert.ok(sub.flowElements.some(n=>n.$type==='bpmn:SubProcess'));
});
test('Циклы, отсутствующие цели и старт по таймеру не дают ложного прогона',async()=>{
  await assert.rejects(expandCalls(processXML(a),[item(a,b),item(b,a)]),/Циклический/);
  await assert.rejects(expandCalls(processXML(a),[]),/Недоступен/);
  const timer=processXML(null).replace('<startEvent id="start"/>','<startEvent id="start"><timerEventDefinition/></startEvent>');
  await assert.rejects(expandCalls(processXML(a),[{key:a,xml:timer}]),/стартовое/);
});
test('Внешние события сохраняют размер и соединения, когда у схем уже есть DI',async()=>{
  const {prepareBpmn}=await import('./bpmn-xml.mjs');
  const main=await prepareBpmn(processXML(a));
  const child=await prepareBpmn(processXML(null));
  const before=await parse(main.xml);
  const after=await parse(await expandCalls(main.xml,[{key:a,xml:child.xml}]));
  for(const id of ['start','end']){
    const bounds=({di})=>di.find(d=>d.bpmnElement.id===id).bounds;
    assert.equal(bounds(after).height,bounds(before).height);
    assert.equal(bounds(after).width,bounds(before).width);
  }
  for(const flow of after.di.filter(d=>d.waypoint)){
    assert.ok(flow.waypoint.every(p=>Number.isFinite(p.x)&&Number.isFinite(p.y)));
  }
});
test('Вложенный вызов без связанного документа не пропускает шаг молча',async()=>{
  await assert.rejects(expandCalls(processXML(a),[item(a,'external')]),/Выберите связанный процесс/);
});
