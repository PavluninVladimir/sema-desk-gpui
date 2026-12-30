import {installLinks,installCallLinks} from './bpmn-links.mjs';

import {installProcessTools} from './bpmn-tools.mjs';
import Modeler from 'bpmn-js/lib/Modeler';
import {prepareBpmn,checkBpmn} from './bpmn-xml.mjs';

const strings={
  'Process started':'Процесс запущен','Process finished':'Процесс завершён','Process canceled':'Процесс отменён',
  'SubProcess started':'Подпроцесс запущен','SubProcess finished':'Подпроцесс завершён','SubProcess canceled':'Подпроцесс отменён',
  '{name} finished':'Завершено · {name}','{name} canceled':'Отменено · {name}',
  'Add pause point':'Добавить точку остановки','Remove pause point':'Убрать точку остановки',
  'Token Simulation':'Симуляция токенов','Simulation Log':'Журнал симуляции','Finished':'Завершено',
  'Pause Simulation':'Пауза','Play Simulation':'Продолжить','Play/Pause Simulation':'Продолжить или приостановить',
  'Reset Simulation':'Сбросить симуляцию','Trigger Event':'Запустить событие','Toggle Simulation Log':'Показать журнал',
  'No Entries':'Пока нет записей','Set Sequence Flow':'Выбрать переход','Found unsupported elements':'Есть неподдерживаемые элементы',
  'Set animation speed = {speed}':'Скорость {speed}','Not supported':'Не поддерживается','Close':'Закрыть',
  'Focus process instance {scopeId}':'Показать экземпляр {scopeId}','{name} started':'Запущено · {name}',
  'Activate hand tool':'Перемещение холста','Activate lasso tool':'Выделить область',
  'Activate create/remove space tool':'Изменить расстояние между элементами',
  'Activate global connect tool':'Соединить элементы',
  'Create start event':'Добавить начальное событие','Create end event':'Добавить конечное событие',
  'Create intermediate/boundary event':'Добавить промежуточное или граничное событие',
  'Create gateway':'Добавить шлюз','Create task':'Добавить задачу',
  'Create data object reference':'Добавить объект данных','Create data store reference':'Добавить хранилище',
  'Create expanded sub-process':'Развёрнутый подпроцесс','Create pool/participant':'Добавить пул',
  'Create group':'Добавить группу','Remove':'Удалить','Delete':'Удалить','Change element':'Изменить элемент',
  'Append task':'Добавить задачу','Append end event':'Добавить конечное событие',
  'Append gateway':'Добавить шлюз','Append intermediate/boundary event':'Добавить событие',
  'Append text annotation':'Добавить комментарий','Task':'Задача','User task':'Пользовательская задача',
  'Service task':'Сервисная задача','Manual task':'Ручная задача','Start event':'Начальное событие',
  'End event':'Конечное событие','Exclusive gateway':'Исключающий шлюз','Parallel gateway':'Параллельный шлюз',
  'Connect using sequence/message flow or association':'Соединить потоком или ассоциацией'
};
function translate(template,params={}) {
  if(template==='Set animation speed = {speed}'){
    const speeds={Slow:'Медленно',Normal:'Обычная скорость',Fast:'Быстро'};
    if(Object.hasOwn(speeds,params.speed))return speeds[params.speed];
  }
  const label=Object.hasOwn(strings,template)?strings[template]:template;
  return label.replace(/\{([^}]+)\}/g,(token,key)=>params[key]??token);
}
const $=id=>document.getElementById(id);
const save=$('save'),cancel=$('cancel'),status=$('status');
let host=$('editor');
let modeler,opened=false,ready=false,closed=false,saving=false;

function report(message,error=false){
  status.textContent=message;
  status.classList.toggle('error',error);
}
function send(message) {
  if (closed) return;
  const bridge=window.webkit?.messageHandlers?.sema;
  if (!bridge?.postMessage) throw Error('Нет связи с приложением Сёма.');
  bridge.postMessage(message);
  closed=true;
  cancel.disabled=save.disabled=true;
}
cancel.onclick=()=>{
  try {send({type:'cancel'});} catch(error) {report(error.message,true);}
};
async function commit(target){
  if (!ready||closed||saving||save.disabled) return;
  saving=true;
  save.disabled=true;
  host.inert=true;
  try {
    modeler.get('directEditing').complete();
    const {xml}=await modeler.saveXML({format:true});
    await checkBpmn(xml,window.semaLimit ?? 131050);
    send({type:'save',data:xml,...(typeof target==='string'?{target}:{})});
    if (typeof target==='string') {
      $('processTools').inert=true;
      report('Открываю процесс…');
    }
  } catch(error) {report(error.message || 'Не удалось сохранить схему.',true);}
  finally {
    saving=false;
    save.disabled=closed;
    host.inert=closed;
  }
}
save.onclick=()=>commit();
document.addEventListener('keydown',event=>{
  if ((event.ctrlKey||event.metaKey)&&event.key.toLowerCase()==='s'){
    event.preventDefault();
    event.stopPropagation();
    commit();
  }
},true);

function controls() {
  const stack=modeler.get('commandStack'),canvas=modeler.get('canvas');
  const update=()=>{
    $('undo').disabled=!stack.canUndo();
    $('redo').disabled=!stack.canRedo();
  };
  modeler.on('commandStack.changed',update);
  $('undo').onclick=()=>stack.undo();
  $('redo').onclick=()=>stack.redo();
  $('minus').onclick=()=>canvas.zoom(Math.max(.2,canvas.zoom()/1.2));
  $('plus').onclick=()=>canvas.zoom(Math.min(4,canvas.zoom()*1.2));
  $('expand').onclick=()=>canvas.zoom('fit-viewport','auto');
  for(const id of ['expand','minus','plus'])$(id).disabled=false;
  update();
  if (host.clientWidth && host.clientHeight) canvas.zoom('fit-viewport','auto');
}
async function load(raw) {
  try {
    const {xml,generated}=await prepareBpmn(raw);
    if (closed)return;
    modeler=new Modeler({container:host,additionalModules:[{translate:['value',translate]}]});
    const {warnings}=await modeler.importXML(xml);
    if (warnings.length) throw Error('Часть схемы не удалось отобразить. Проверьте связи и координаты.');
    if (closed)return;
    activate(generated);
  } catch(error) {
    host.inert=true;
    report((error.message||'Не удалось открыть схему.')+' Нажмите «Отмена».',true);
  }
}
window.semaOpen=raw=>{
  if (opened || closed) return false;
  opened=true;
  load(raw);
  return true;
};

// Keep the current canvas painted until the entire next model is ready.
// The local Desk bridge supplies only a freshly resolved destination.
function activate(generated) {
    controls();
    installProcessTools(modeler,translate);
    installLinks(modeler,$('call'),commit);
    installCallLinks(modeler,commit);
    const back=window.semaProcesses?.find(p=>p.back);
    $('backProcess').hidden=!back;
    $('backProcess').onclick=null;
    if(back){
      $('backProcess').hidden=false;
      $('backProcess').title='Сохранить и вернуться · '+back.title;
      $('backProcess').onclick=()=>commit(back.key);
    }
    report(generated?'Элементы размещены автоматически.':'');
    ready=true;
    save.disabled=false;

}
window.semaSwitchBpmn=async(raw,limit,processes)=>{
  if (!closed || !ready || !modeler) return false;
  ready=false;
  const {xml,generated}=await prepareBpmn(raw);
  const next=host.cloneNode(false);
  next.removeAttribute('id');
  next.inert=true;
  next.style.cssText='position:fixed;inset:0;visibility:hidden;pointer-events:none';
  document.body.append(next);
  let replacement;
  try {
    replacement=new Modeler({container:next,additionalModules:[{translate:['value',translate]}]});
    const {warnings}=await replacement.importXML(xml);
    if(warnings.length) throw Error('Не удалось импортировать связанный процесс.');
  } catch(error) {
    replacement?.destroy();
    next.remove();
    throw error;
  }
  modeler.destroy();
  for (const id of ['openProcess','processUnavailable','processPicker']) $(id)?.remove();
  $('issues').hidden=true;
  $('findings').replaceChildren();
  $('feedback').textContent='';
  next.removeAttribute('style');
  next.id='editor';
  host.replaceWith(next);
  host=next;
  modeler=replacement;
  window.semaLimit=limit;
  window.semaProcesses=processes;
  closed=false;
  host.inert=$('processTools').inert=cancel.disabled=false;
  modeler.get('canvas').resized();
  activate(generated);
  return true;
};
