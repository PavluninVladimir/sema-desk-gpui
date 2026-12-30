import test from 'node:test';
import assert from 'node:assert/strict';
import {BpmnModdle} from 'bpmn-moddle';
import {validateProcess} from './bpmn-validation.mjs';

const flow=(a,b,extra='')=>`<sequenceFlow id="f_${a}_${b}" sourceRef="${a}" targetRef="${b}" ${extra}/>`;
const chain=(...ids)=>ids.slice(1).map((b,i)=>flow(ids[i],b)).join('');
const base='<startEvent id="start"/><endEvent id="end"/>';
async function inspect(body){
  const {rootElement,warnings}=await new BpmnModdle().fromXML(
    `<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" targetNamespace="urn:sema">
    <process id="p">${body}</process></definitions>`);
  assert.deepEqual(warnings,[]);
  const issues=validateProcess(rootElement);
  assert.deepEqual(issues,validateProcess(rootElement));
  return issues;
}

test('Последовательность без списков incoming/outgoing и с корректным подпроцессом',async()=>{
  const inner='<startEvent id="s"/><task id="t"/><endEvent id="e"/>'+chain('s','t','e');
  assert.deepEqual(await inspect(base+'<subProcess id="sub">'+inner+'</subProcess>'+chain('start','sub','end')),[]);
});
test('Отдельная проверка циклов, недостижимости и границ подпроцесса',async()=>{
  const inner='<startEvent id="s"/><endEvent id="e"/><task id="lost"/><task id="loop"/>'+
    flow('s','e')+flow('s','loop')+flow('loop','loop');
  const issues=await inspect(base+'<subProcess id="sub" name="Сбор">'+inner+'</subProcess>'+
    chain('start','sub','end')+flow('start','lost'));
  assert.ok(issues.some(i=>i.id==='lost'&&i.scope==='Сбор'&&/недостижим/.test(i.message)));
  assert.ok(issues.some(i=>i.id==='loop'&&/нет пути/.test(i.message)));
  assert.ok(issues.some(i=>i.id==='f_start_lost'&&i.scope==='p'&&i.severity==='error'));
});
test('Нельзя соединить конец с началом или оставить поток без цели',async()=>{
  const issues=await inspect(base+flow('end','start')+'<sequenceFlow id="broken" sourceRef="start"/>');
  for(const id of ['start','end','f_end_start','broken'])assert.ok(issues.some(i=>i.id===id&&i.severity==='error'));
});
test('Условие альтернативного шлюза и исключение для потока по умолчанию',async()=>{
  const issues=await inspect(base+'<exclusiveGateway id="g" default="f_g_end"/><task id="a"/>'+
    chain('start','g','end')+chain('g','a','end'));
  assert.deepEqual(issues.map(i=>[i.id,i.severity]),[['f_g_a','warning']]);
});
test('Событийный шлюз направляет поток к принимающему событию или задаче получения',async()=>{
  const paths=base+'<eventBasedGateway id="g"/><intermediateCatchEvent id="wait"><timerEventDefinition/></intermediateCatchEvent>'+
    chain('start','g','wait','end')+chain('g','msg','end');
  assert.deepEqual(await inspect(paths+'<receiveTask id="msg"/>'),[]);
  const wrong=await inspect(paths+'<task id="msg"/>');
  assert.ok(wrong.some(i=>i.id==='f_g_msg'&&i.severity==='error'));
});
test('Неявные переходы по ссылке, таймеру и обработчику компенсации',async()=>{
  const xml=base+`<task id="a"/>
    <boundaryEvent id="timer" attachedToRef="a"><timerEventDefinition/></boundaryEvent>
    <boundaryEvent id="comp" attachedToRef="a"><compensateEventDefinition/></boundaryEvent>
    <task id="undo" isForCompensation="true"/>
    <association id="assoc" sourceRef="comp" targetRef="undo" associationDirection="One"/>
    <intermediateThrowEvent id="from"><linkEventDefinition name="jump"/></intermediateThrowEvent>
    <intermediateCatchEvent id="to"><linkEventDefinition name="jump"/></intermediateCatchEvent>`+
    chain('start','a','from')+flow('to','end')+flow('timer','end');
  assert.deepEqual(await inspect(xml),[]);
});
test('Событийный подпроцесс и произвольный порядок не требуют обычных связей',async()=>{
  const xml=base+`<subProcess id="event" triggeredByEvent="true">
    <startEvent id="message"><messageEventDefinition/></startEvent><endEvent id="exit"/>
    ${flow('message','exit')}</subProcess>
    <adHocSubProcess id="adhoc"><task id="independent"/></adHocSubProcess>`+
    chain('start','adhoc','end');
  assert.deepEqual(await inspect(xml),[]);
});
test('Неявное начало или завершение процесса даёт только предупреждение',async()=>{
  const issues=await inspect('<task id="only"/>');
  assert.ok(issues.length&&issues.every(i=>i.severity==='warning'));
});
test('Оборванная стрелка без узлов видна в результатах',async()=>{
  const issues=await inspect('<sequenceFlow id="orphan"/>');
  assert.ok(issues.some(i=>i.id==='orphan'&&i.severity==='error'));
});
test('Направление шлюза не должно противоречить числу выходов',async()=>{
  const body=base+'<parallelGateway id="g" gatewayDirection="Converging"/><task id="a"/>'+
    chain('start','g','end')+chain('g','a','end');
  const issues=await inspect(body);
  assert.deepEqual(issues.map(i=>[i.id,i.severity]),[['g','error']]);
});
