import {BpmnModdle} from 'bpmn-moddle';
import {prepareBpmn} from './bpmn-xml.mjs';

// Walk containment only. IDREFs in moddle point at objects, so assigning new
// IDs to a fresh import also updates event, label, lane and waypoint references.
function contents(root){
  const found=new Set([root]);
  for(const node of found){
    for(const prop of node.$descriptor?.properties??[]){
      if(prop.isReference||prop.isVirtual||prop.isAttr)continue;
      const value=node[prop.name];
      for(const child of Array.isArray(value)?value:[value]){
        if(child?.$type)found.add(child);
      }
    }
  }
  return [...found];
}

function replaceCall(model,defs,call){
  const sub=model.create('bpmn:SubProcess');
  for(const prop of sub.$descriptor.properties){
    if(!prop.isVirtual&&Object.hasOwn(call,prop.name))sub.set(prop.name,call[prop.name]);
  }
  sub.$parent=call.$parent;
  for(const node of contents(defs)){
    for(const prop of node.$descriptor?.properties??[]){
      if(prop.isVirtual)continue;
      const value=node[prop.name];
      if(value===call)node.set(prop.name,sub);
      else if(Array.isArray(value)){
        const index=value.indexOf(call);
        if(index!==-1)value[index]=sub;
      }
    }
  }
  return sub;
}

function move(di,x,y){
  for(const box of [di.bounds,di.label?.bounds]){
    if(!box)continue;
    const right=x(box.x+box.width),bottom=y(box.y+box.height);
    box.x=x(box.x);box.y=y(box.y);
    box.width=right-box.x;box.height=bottom-box.y;
  }
  for(const point of di.waypoint??[]){
    point.x=x(point.x);
    point.y=y(point.y);
  }
}

// Insert space at the edges of the old call. Transform connector endpoints
// along with shapes and enclosing lanes so their shared borders stay joined.
function embed(plane,shape,children){
  const points=children.flatMap(d=>[d.bounds,d.label?.bounds,...(d.waypoint??[])].filter(Boolean));
  if(!points.length||!shape?.bounds)throw Error('Для вызова процесса не хватает координат BPMN.');
  const left=Math.min(...points.map(p=>p.x)),top=Math.min(...points.map(p=>p.y));
  const width=Math.max(...points.map(p=>p.x+(p.width??0)))-left+80;
  const height=Math.max(...points.map(p=>p.y+(p.height??0)))-top+100;
  const b=shape.bounds;
  const grow=(min,size,needed)=>v=>v+Math.min(1,Math.max(0,(v-min)/size))*Math.max(0,needed-size);
  if(!(b.width>0&&b.height>0))throw Error('Проверьте размеры фигуры вызова.');
  const mapX=grow(b.x,b.width,width),mapY=grow(b.y,b.height,height);
  // Keep unrelated circles and tasks at their original sizes. Stretch only
  // the expanded node, surrounding containers and their crossing edges.
  const offsets=new Map();
  for(const di of plane.planeElement){
    const box=di.bounds;
    if(!box)continue;
    if(di===shape||di.isExpanded||['bpmn:Lane','bpmn:Participant'].includes(di.bpmnElement?.$type)){
      move(di,mapX,mapY);
      continue;
    }
    const cx=box.x+box.width/2,cy=box.y+box.height/2;
    const dx=mapX(cx)-cx,dy=mapY(cy)-cy;
    offsets.set(di.bpmnElement,{dx,dy});
    move(di,x=>x+dx,y=>y+dy);
  }
  for(const di of plane.planeElement){
    if(di.bounds)continue;
    const points=di.waypoint??[];
    const first=points[0],last=points.at(-1);
    const start=offsets.get(di.bpmnElement?.sourceRef),end=offsets.get(di.bpmnElement?.targetRef);
    const originalStart=start&&first&&{x:first.x+start.dx,y:first.y+start.dy};
    const originalEnd=end&&last&&{x:last.x+end.dx,y:last.y+end.dy};
    move(di,mapX,mapY);
    if(originalStart)Object.assign(first,originalStart);
    if(originalEnd)Object.assign(last,originalEnd);
  }
  shape.isExpanded=true;
  for(const di of children){
    move(di,x=>x+b.x+40-left,y=>y+b.y+56-top);
    di.$parent=plane;
    plane.planeElement.push(di);
  }
}

export async function expandCalls(xml,processes=[]){
  const catalog=new Map(processes.map(p=>[p.key,p]));
  const model=new BpmnModdle(),used=new Set();
  let count=0,total=0;
  async function read(raw){
    const prepared=await prepareBpmn(raw);
    total+=prepared.xml.length;
    if(total>4000000)throw Error('Для симуляции требуется слишком много элементов.');
    const {rootElement,warnings}=await model.fromXML(prepared.xml);
    if(warnings.length)throw Error('Не удалось восстановить связи процесса.');
    return rootElement;
  }
  async function expand(defs,trail){
    const calls=contents(defs).filter(n=>n.$type==='bpmn:CallActivity');
    for(const call of calls){
      if(!call.calledElement?.startsWith('sema_')){
        throw Error('Выберите связанный процесс для вызова «'+(call.name||call.id)+'».');
      }
      const key=call.calledElement,item=catalog.get(key);
      if(trail.includes(key))throw Error('Циклический вызов процесса «'+(item?.title||key)+'».');
      if(!item?.xml)throw Error('Недоступен вызываемый процесс «'+(call.name||key)+'».');
      if(++count>64||trail.length>=12)throw Error('Слишком много вложенных вызовов для симуляции.');
      const child=await read(item.xml);
      const candidates=(child.rootElements??[]).filter(n=>n.$type==='bpmn:Process');
      const matches=candidates.length===1?candidates:candidates.filter(n=>key.endsWith('_'+n.id));
      if(matches.length!==1)throw Error('Не удалось однозначно определить вызываемый процесс.');
      const proc=matches[0];
      const starts=(proc.flowElements??[]).filter(n=>n.$type==='bpmn:StartEvent');
      if(starts.length!==1||starts[0].eventDefinitions?.length||starts[0].eventDefinitionRef?.length){
        throw Error('Для автоматического вызова «'+(item.title||key)+'» нужно одно обычное стартовое событие.');
      }
      const childPlane=child.diagrams.find(d=>d.plane.bpmnElement===proc)?.plane;
      if(!childPlane)throw Error('Нужна отдельная разметка вызываемого процесса без общих пулов.');
      const visible=new Set((childPlane.planeElement??[]).map(d=>d.bpmnElement));
      if(proc.flowElements.some(n=>(n.$instanceOf('bpmn:FlowNode')||n.$type==='bpmn:SequenceFlow')&&!visible.has(n))){
        throw Error('На схеме вызываемого процесса не видны все действия и связи.');
      }
      const prefix='SemaCall'+count+'_';
      for(const n of contents(child)){
        if(!n.id)continue;
        let id=prefix+n.id;
        while(used.has(id))id='_'+id;
        n.id=id;
        used.add(id);
      }
      await expand(child,[...trail,key]);
      const plane=defs.diagrams.find(d=>d.plane.planeElement?.some(el=>el.bpmnElement===call))?.plane;
      if(!plane)throw Error('На схеме нет фигуры вызова «'+(call.name||key)+'».');
      const shape=plane.planeElement.find(el=>el.bpmnElement===call);
      const sub=replaceCall(model,defs,call);
      for(const attr of ['flowElements','laneSets','artifacts']){
        for(const node of proc[attr]??[]){
          node.$parent=sub;
          sub.get(attr).push(node);
        }
      }
      for(const extra of child.rootElements){
        if(!['bpmn:Process','bpmn:Collaboration'].includes(extra.$type)){
          extra.$parent=defs;
          defs.rootElements.push(extra);
        }
      }
      const nested=new Set(contents(sub));
      for(const diagram of child.diagrams){
        if(diagram.plane!==childPlane&&nested.has(diagram.plane.bpmnElement)){
          diagram.$parent=defs;
          defs.diagrams.push(diagram);
        }
      }
      embed(plane,shape,childPlane.planeElement??[]);
    }
  }
  const defs=await read(xml);
  for(const n of contents(defs))if(n.id)used.add(n.id);
  await expand(defs,[]);
  const result=await model.toXML(defs);
  const check=await model.fromXML(result.xml);
  if(check.warnings.length)throw Error('После раскрытия вызова остались несвязанные элементы BPMN.');
  return result.xml;
}
