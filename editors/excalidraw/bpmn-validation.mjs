// Check the semantic model, not the visible DI plane. The XML may omit
// incoming/outgoing lists, including on old diagrams created by Desk.
const is=(node,type)=>node?.$instanceOf?.('bpmn:'+type) || node?.$type==='bpmn:'+type;
const eventDefs=node=>[...(node.eventDefinitions??[]),...(node.eventDefinitionRef??[])];
const link=node=>eventDefs(node).find(def=>is(def,'LinkEventDefinition'));
const independent=node=>node.isForCompensation || node.triggeredByEvent;

function reachable(roots,adjacent){
  const found=new Set(roots);
  for(const node of found)for(const next of adjacent.get(node)??[])found.add(next);
  return found;
}

export function validateProcess(definitions){
  const issues=[];
  const containers=(definitions?.rootElements??[]).filter(el=>is(el,'Process'));
  if(!containers.length){
    issues.push({id:definitions?.id??'',scope:'Схема',severity:'warning',message:'На схеме нет процессов для проверки.'});
  }
  for(const container of containers){
    const scope=container.name||container.id||'Процесс';
    function report(node,message,severity='error'){
      issues.push({id:node.id||container.id||'',message,severity,scope});
    }
    const items=container.flowElements??[];
    const nodes=items.filter(el=>is(el,'FlowNode'));
    const incoming=new Map(),outgoing=new Map(),next=new Map(),prev=new Map();
    const starts=nodes.filter(n=>is(n,'StartEvent'));
    const ends=nodes.filter(n=>is(n,'EndEvent'));
    for(const n of nodes){
      incoming.set(n,[]);outgoing.set(n,[]);next.set(n,[]);prev.set(n,[]);
      if(is(n,'SubProcess'))containers.push(n);
    }
    if(!nodes.length){
      report(container,'Нет действий или событий для проверки.','warning');
      for(const flow of items.filter(el=>is(el,'SequenceFlow'))){
        report(flow,'У потока нет начала и конца внутри этого процесса.');
      }
      continue;
    }
    if(container.triggeredByEvent && (starts.length!==1||!eventDefs(starts[0]).length)){
      report(container,'Событийному подпроцессу нужно одно стартовое событие с триггером.');
    }
    const adHoc=is(container,'AdHocSubProcess');
    if(!adHoc&&!starts.length)report(container,'Начало процесса не обозначено стартовым событием.','warning');
    if(!adHoc&&!ends.length)report(container,'Завершение процесса не обозначено конечным событием.','warning');

    function connect(a,b){next.get(a).push(b);prev.get(b).push(a);}
    for(const flow of items.filter(el=>is(el,'SequenceFlow'))){
      const a=flow.sourceRef,b=flow.targetRef;
      if(!next.has(a)||!next.has(b)){
        report(flow,'Проверьте начало и конец потока. Оба элемента должны находиться в одном процессе или подпроцессе.');
        continue;
      }
      if(is(a,'EndEvent')||independent(a)||is(a,'IntermediateThrowEvent')&&link(a)){
        report(flow,'Поток не может выходить из этого элемента.');
        continue;
      }
      if(is(b,'StartEvent')||is(b,'BoundaryEvent')||independent(b)||is(b,'IntermediateCatchEvent')&&link(b)){
        report(flow,'Поток не может входить в этот элемент.');
        continue;
      }
      incoming.get(b).push(flow);
      outgoing.get(a).push(flow);
      connect(a,b);
      if(flow.conditionExpression){
        if(is(a,'ParallelGateway')||is(a,'EventBasedGateway')||is(a,'Event')){
          report(flow,'Условие недопустимо на выходе из события, параллельного или событийного шлюза.');
        }else if(a.default===flow){
          report(flow,'Условие потока по умолчанию будет проигнорировано.','warning');
        }
      }
    }

    // Boundary events and link events introduce edges outside SequenceFlow.
    const catches=new Map();
    for(const n of nodes){
      if(is(n,'BoundaryEvent')){
        if(!next.has(n.attachedToRef)||!is(n.attachedToRef,'Activity')){
          report(n,'Прикрепите граничное событие к действию в этом процессе.');
        }else connect(n.attachedToRef,n);
      }
      if(is(n,'IntermediateCatchEvent')&&link(n)){
        const key=link(n).name;
        if(!key||catches.has(key))report(n,'Принимающей ссылке нужно уникальное имя.');
        else catches.set(key,n);
      }
    }
    for(const n of nodes){
      if(is(n,'IntermediateThrowEvent')&&link(n)){
        const target=catches.get(link(n).name);
        if(target)connect(n,target);
        else report(n,'Для передающей ссылки нет принимающего события с тем же именем.');
      }
    }

    const enabled=nodes.filter(n=>!independent(n));
    const roots=enabled.filter(n=>is(n,'StartEvent')||n.instantiate||
      (!starts.length&&!prev.get(n).length&&!is(n,'BoundaryEvent')&&!link(n)));
    const fromStart=reachable(roots,next);
    const toEnd=reachable(ends,prev);
    for(const n of enabled){
      const ins=incoming.get(n),outs=outgoing.get(n);
      const compensation=is(n,'BoundaryEvent')&&eventDefs(n).some(d=>is(d,'CompensateEventDefinition'));
      if(compensation){
        if(outs.length)report(n,'Свяжите компенсацию с обработчиком ассоциацией вместо потока.');
        continue;
      }
      if(n.default&&!outs.includes(n.default))report(n,'Поток по умолчанию должен выходить из этого элемента.');
      if(is(n,'StartEvent')&&!outs.length)report(n,'Проведите исходящий поток от стартового события.');
      if(is(n,'EndEvent')&&!ins.length)report(n,'Подведите входящий поток к конечному событию.');
      if(is(n,'Gateway')){
        if(ins.length<2&&outs.length<2)report(n,'Шлюз не объединяет и не разделяет потоки.','warning');
        if(!outs.length&&!is(n,'EventBasedGateway'))report(n,'У шлюза нет исходящего потока.');
        if(n.gatewayDirection==='Diverging'&&ins.length>1){
          report(n,'Для расходящегося шлюза оставьте один вход или измените направление шлюза.');
        }
        if(n.gatewayDirection==='Converging'&&outs.length>1){
          report(n,'Для сходящегося шлюза оставьте один выход или измените направление шлюза.');
        }
        if(is(n,'EventBasedGateway')){
          if(outs.length<2)report(n,'Добавьте как минимум два выхода из событийного шлюза.');
          for(const flow of outs){
            const target=flow.targetRef;
            if(!is(target,'ReceiveTask')&&!is(target,'IntermediateCatchEvent')){
              report(flow,'После событийного шлюза ожидается принимающее событие или задача получения.');
            }else if(incoming.get(target).length>1){
              report(target,'У элемента после событийного шлюза должен быть единственный вход.');
            }
          }
        }
        if((is(n,'ExclusiveGateway')||is(n,'InclusiveGateway'))&&outs.length>1){
          for(const flow of outs)if(flow!==n.default&&!flow.conditionExpression&&!flow.name?.trim()){
            report(flow,'Укажите условие ветки или обозначьте выход по умолчанию.','warning');
          }
        }
      }
      if(adHoc)continue;
      if(!fromStart.has(n)){
        report(n,'Элемент недостижим от начала процесса. Проверьте входящие потоки.','warning');
      }else if(ends.length&&!toEnd.has(n)&&!is(n,'StartEvent')){
        report(n,'От элемента нет пути к конечному событию. Проверьте выходы и циклы.','warning');
      }
    }
  }
  return issues;
}
