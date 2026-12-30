import {BpmnModdle} from 'bpmn-moddle';
import {layoutProcess} from 'bpmn-auto-layout';

async function read(raw) {
  if (typeof raw !== 'string' || !raw.trim() || /<!DOCTYPE|<!ENTITY/i.test(raw)) {
    throw Error('Ожидался BPMN 2.0 XML без внешних объявлений.');
  }
  const parser=new BpmnModdle();
  let parsed;
  try { parsed=await parser.fromXML(raw); }
  catch { throw Error('Проверьте синтаксис XML и пространство имён BPMN 2.0.'); }
  if (parsed.warnings.length || parsed.rootElement?.$type!=='bpmn:Definitions') {
    throw Error('Не удалось прочитать все элементы и связи BPMN. Исходник не изменён.');
  }
  return {parser,definitions:parsed.rootElement};
}

export async function prepareBpmn(raw) {
  const {parser,definitions}=await read(raw);
  if (definitions.diagrams?.length) return {xml:raw,generated:false};
  const processes=definitions.rootElements?.filter(el=>el.$type==='bpmn:Process') ?? [];
  if (processes.length!==1 || definitions.rootElements.some(el=>el.$type==='bpmn:Collaboration')) {
    throw Error('Для схемы с несколькими процессами нужна готовая разметка BPMNDI.');
  }
  const process=processes[0];
  const elements=process.flowElements ?? [];
  if (!process.id || !elements.length || process.artifacts?.length || process.laneSets?.length) {
    throw Error('Для этой схемы требуется разметка BPMNDI.');
  }
  // Старый шаблон Сёмы задавал sourceRef/targetRef без списков концов.
  // Без восстановления incoming/outgoing автолэйаут не рисует стрелки.
  for (const flow of elements) {
    if (!flow.id) throw Error('Задайте идентификаторы всем элементам процесса.');
    if (flow.$type!=='bpmn:SequenceFlow') continue;
    for (const [node,relation] of [[flow.sourceRef,'outgoing'],[flow.targetRef,'incoming']]) {
      if (!node?.$instanceOf('bpmn:FlowNode')) throw Error('Проверьте начало и конец перехода.');
      const refs=node.get(relation);
      if (!refs.includes(flow)) refs.push(flow);
    }
  }
  let xml;
  try {
    const normalized=await parser.toXML(definitions);
    xml=await layoutProcess(normalized.xml);
  } catch { throw Error('Не удалось автоматически разместить элементы процесса.'); }
  const layout=await read(xml);
  const items=layout.definitions.diagrams?.[0]?.plane?.planeElement ?? [];
  const visible=new Set(items.map(item=>item.bpmnElement?.id));
  if (elements.some(el=>!visible.has(el.id))) {
    throw Error('Автоматическая раскладка скрыла бы часть схемы. Требуется готовая разметка BPMNDI.');
  }
  return {xml,generated:true};
}

export async function checkBpmn(xml,limit) {
  const max=Number.isSafeInteger(limit) && limit >= 0 ? Math.min(limit,131050) : 131050;
  const bytes=new TextEncoder().encode(xml).length;
  if (bytes>max) throw Error('Для схемы требуется '+bytes+' байт, доступно '+max+'. Сократите схему или освободите место на странице.');
  const {definitions}=await read(xml);
  if (!definitions.diagrams?.length) throw Error('В экспорте отсутствует разметка схемы.');
}
