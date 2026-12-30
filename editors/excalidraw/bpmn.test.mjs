import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {Script} from 'node:vm';
import {BpmnModdle} from 'bpmn-moddle';
import {prepareBpmn,checkBpmn} from './bpmn-xml.mjs';

const template=`<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" targetNamespace="urn:sema">
  <process id="Process_1">
    <startEvent id="Start" name="Начало"/>
    <task id="Task" name="Действие"/>
    <endEvent id="End" name="Конец"/>
    <sequenceFlow id="Flow_1" sourceRef="Start" targetRef="Task"/>
    <sequenceFlow id="Flow_2" sourceRef="Task" targetRef="End"/>
  </process>
</definitions>`;

test('BPMN без разметки получает три фигуры и обе стрелки исходного процесса',async()=>{
  const {xml,generated}=await prepareBpmn(template);
  assert.equal(generated,true);
  const {rootElement,warnings}=await new BpmnModdle().fromXML(xml);
  assert.deepEqual(warnings,[]);
  const plane=rootElement.diagrams[0].plane.planeElement;
  assert.deepEqual(plane.filter(el=>el.$type==='bpmndi:BPMNShape').map(el=>el.bpmnElement.id).sort(),['End','Start','Task']);
  const edges=plane.filter(el=>el.$type==='bpmndi:BPMNEdge');
  assert.equal(edges.length,2);
  assert.deepEqual(edges.map(el=>[el.bpmnElement.sourceRef.id,el.bpmnElement.targetRef.id]),[['Start','Task'],['Task','End']]);
  assert.ok(edges.every(el=>el.waypoint.length>=2));
  assert.equal(plane.find(el=>el.bpmnElement.id==='Task').bpmnElement.name,'Действие');
});

test('Готовая BPMNDI с перемещённой фигурой остаётся без перераскладки',async()=>{
  const {xml}=await prepareBpmn(template);
  const custom=xml.replace(/<dc:Bounds x="[^"]+"/,'<dc:Bounds x="888.5"');
  assert.notEqual(xml,custom);
  assert.deepEqual(await prepareBpmn(custom),{xml:custom,generated:false});
});

test('Повреждённые или неполные данные не превращаются в пустой холст',async()=>{
  for (const raw of ['', '<foo/>','<!DOCTYPE x>'+template,template.replace('sourceRef="Task"','sourceRef="Broken"'),template.replace('id="Task"','id="End"')]){
    await assert.rejects(prepareBpmn(raw));
  }
  await assert.rejects(checkBpmn(template));
});

test('При сохранении BPMN сравниваются байты UTF-8 и доступное место',async()=>{
  const {xml}=await prepareBpmn(template);
  const bytes=Buffer.byteLength(xml);
  assert.ok(bytes>xml.length);
  await checkBpmn(xml,bytes);
  await assert.rejects(checkBpmn(xml,bytes-1),/доступно/);
  await assert.rejects(checkBpmn(xml,0),/доступно/);
});

test('Встроены шрифт, лицензия и защищённый сценарий BPMN',()=>{
  const html=readFileSync('dist/bpmn/index.html','utf8');
  assert.ok(html.includes('data:font/woff2;base64,'));
  assert.ok(html.includes('Camunda Services GmbH'));
  const scripts=[...html.matchAll(/<script>([\s\S]*?)<\/script>/gi)];
  assert.equal(scripts.length,1);
  const js=scripts[0][1];
  new Script(js);
  const hash=createHash('sha256').update(js).digest('base64');
  assert.ok(html.includes("script-src 'sha256-"+hash+"'"));
  for (const name of ['connect-src','object-src','frame-src','base-uri','form-action']) assert.ok(html.includes(name+" 'none'"));
  for (const id of ['save','cancel','undo','redo','plus','minus','expand']) assert.ok(html.includes('id="'+id+'"'));
  const styles=html.match(/<style>([\s\S]*?)<\/style>/)[1].replace(/\/\*[\s\S]*?\*\//g,'');
  for(const match of styles.matchAll(/url\(\s*['"]?([^)'"]+)/g))assert.ok(match[1].startsWith('data:'),match[1].slice(0,100));
});
