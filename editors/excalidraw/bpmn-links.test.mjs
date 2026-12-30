import {test} from 'node:test';
import assert from 'node:assert/strict';
import {BpmnModdle} from 'bpmn-moddle';
import {installLinks} from './bpmn-links.mjs';

const targets=[
  {key:'sema_17_Proc1',name:'Проверка',title:'Проектирование',project:'Документы'},
  {key:'sema_28_Proc2',name:'Оплата',title:'Счёт',project:'Продажи'}
];

// Keep the harness local to this test process. Use actual moddle objects for
// XML serialization and tiny DOM stubs for the modeler's toolbar.
function setup(t,processes=targets){
  const events={},ui={},opened=[],moddle=new BpmnModdle();
  let selected=[];
  const root={type:'bpmn:Process',children:[]};
  const selection={get:()=>selected,select:s=>{selected=[s];events['selection.changed']();}};
  const modeler={
    on(names,fn){for(const name of [names].flat())events[name]=fn;},
    get(name){return {
      selection,
      modeling:{
        createShape(attributes,point,parent){
          const el={...attributes,...point,parent,width:100};
          parent.children.push(el);
          return el;
        },
        updateProperties(el,data){Object.assign(el.businessObject,data);}
      },
      canvas:{getRootElement:()=>root,scrollToElement(){}},
      directEditing:{complete(){}},
      bpmnFactory:moddle
    }[name];}
  };
  const make=()=>({
    setAttribute(){},addEventListener(){},showModal(){this.open=true;},close(){this.open=false;},
    querySelector(s){return ui[s]??=(make());},add(){},
    after(...nodes){for(const n of nodes)ui[n.id]=n;}
  });
  const button=make();
  globalThis.document={body:{append(el){ui[el.id]=el;}},createElement:make};
  globalThis.window={semaProcesses:processes};
  globalThis.Option=class {};
  t.after(()=>{delete globalThis.document;delete globalThis.window;delete globalThis.Option;});
  installLinks(modeler,button,key=>opened.push(key));
  const choose=key=>{button.onclick();ui.select.value=key;ui['#processApply'].onclick();};
  return {choose,root,events,ui,opened,button,moddle,selection};
}

test('Вызов записывает calledElement в XML и меняет выбранный узел без дублирования',async t=>{
  const {choose,root,ui,opened,moddle}=setup(t);
  assert.equal(ui.openProcess.hidden,true);
  choose(targets[0].key);
  assert.equal(ui.openProcess.hidden,false);
  const el=root.children[0];
  const {xml}=await moddle.toXML(el.businessObject);
  assert.match(xml,/calledElement="sema_17_Proc1"/);
  choose(targets[1].key);
  assert.equal(root.children.length,1);
  assert.equal(el.businessObject.calledElement,targets[1].key);
  assert.equal(el.businessObject.name,'Оплата');
  await ui.openProcess.onclick();
  assert.deepEqual(opened,[targets[1].key]);
});
test('Неизвестный ключ и пустой каталог не дают открыть посторонний процесс',async t=>{
  const {selection,ui,opened,button}=setup(t,[]);
  selection.select({type:'bpmn:CallActivity',businessObject:{calledElement:'another'}});
  assert.equal(ui.processUnavailable.hidden,false);
  button.onclick();
  assert.equal(ui['#processApply'].disabled,true);
  await ui.openProcess.onclick();
  assert.deepEqual(opened,[]);
});
test('Симуляция закрывает диалог и запрещает изменение и переход до остановки',async t=>{
  const {choose,events,ui,button,root,opened}=setup(t);
  choose(targets[0].key);
  button.onclick();
  events['tokenSimulation.toggleMode']({active:true});
  assert.equal(ui.processPicker.open,false);
  assert.equal(button.disabled,true);
  assert.equal(ui.openProcess.hidden,true);
  choose(targets[1].key);
  await ui.openProcess.onclick();
  assert.deepEqual(opened,[]);
  assert.equal(root.children[0].businessObject.calledElement,targets[0].key);
  events['tokenSimulation.toggleMode']({active:false});
  assert.equal(ui.openProcess.hidden,false);
});
test('Соединение без координат не портит положение новой задачи',t=>{
  const {root,choose}=setup(t);
  root.children.push({type:'bpmn:SequenceFlow',width:0});
  choose(targets[0].key);
  assert.ok(Number.isFinite(root.children[1].x));
});
