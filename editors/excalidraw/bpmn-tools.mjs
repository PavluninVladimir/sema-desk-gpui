import {SCOPE_CREATE_EVENT,SCOPE_DESTROYED_EVENT,RESET_SIMULATION_EVENT} from 'bpmn-js-token-simulation/lib/util/EventHelper';
import {processProgress} from './bpmn-progress.mjs';
import simulation from 'bpmn-js-token-simulation';
import Modeler from 'bpmn-js/lib/Modeler';
import {expandCalls} from './bpmn-expand.mjs';
import {installSubprocesses} from './bpmn-subprocess.mjs';
import {validateProcess} from './bpmn-validation.mjs';

export function installProcessTools(modeler,translate){
  const $=id=>document.getElementById(id);
  const simulate=$('simulate'),validate=$('validate'),panel=$('issues'),feedback=$('feedback');
  const focus=installSubprocesses(modeler,$('subprocess'));
  const canvas=modeler.get('canvas'),registry=modeler.get('elementRegistry');
  let session=null;
  let active=false,marks=[];
  function clear(){
    for(const [id,marker] of marks){
      if(registry.get(id))canvas.removeMarker(id,marker);
    }
    marks=[];
    panel.hidden=true;
    $('findings').replaceChildren();
    feedback.textContent='';
  }
  function check(){
    modeler.get('directEditing').complete();
    clear();
    const issues=validateProcess(modeler.getDefinitions());
    const errors=issues.filter(x=>x.severity==='error').length;
    feedback.textContent=issues.length?'Ошибок — '+errors+' · Предупреждений — '+(issues.length-errors):'Ошибок не найдено';
    panel.hidden=!issues.length;
    for(const {id,scope,severity,message} of issues){
      const el=registry.get(id);
      if(el && el.parent){
        const marker='sema-'+severity;
        canvas.addMarker(id,marker);
        marks.push([id,marker]);
      }
      const row=document.createElement('button'),label=document.createElement('small');
      row.className=severity;
      label.textContent=(severity==='error'?'Ошибка':'Предупреждение')+' · '+scope+' · '+(el?.businessObject?.name||id);
      row.append(label,document.createTextNode(message));
      row.onclick=()=>{if(!focus(id))feedback.textContent='Выберите процесс на основном холсте.';};
      $('findings').append(row);
    }
    return errors===0;
  }
  const zoomButtons=['minus','plus','expand'].map($);
  const originalZoom=zoomButtons.map(el=>el.onclick);
  function finish(){
    if(session){
      session.get('toggleMode').toggleMode(false);
      session.destroy();
      session=null;
    }
    $('simulationCanvas')?.remove();
    active=false;
    document.body.classList.remove('running');
    simulate.setAttribute('aria-pressed','false');
    simulate.textContent='▷ Симуляция токенов';
    $('save').disabled=false;
    $('editor').inert=false;
    zoomButtons.forEach((b,i)=>b.onclick=originalZoom[i]);
    feedback.textContent='';
    canvas.resized();
  }
  async function switchMode(){
    if(active){finish();return;}
    if(simulate.disabled||$('save').disabled||!check())return;
    clear();
    simulate.disabled=true;
    $('save').disabled=true;
    $('editor').inert=true;
    document.body.classList.add('running');
    try{
      const {xml}=await modeler.saveXML({format:true});
      const linked=registry.filter(e=>e.type==='bpmn:CallActivity'&&!e.labelTarget);
      if(linked.some(e=>!e.businessObject.calledElement?.startsWith('sema_'))){
        throw Error('Выберите связанный процесс для каждого вызова.');
      }
      const source=linked.length?await expandCalls(xml,window.semaProcesses??[]):xml;
      const host=document.createElement('main');
      host.id='simulationCanvas';
      $('workspace').prepend(host);
      session=new Modeler({container:host,additionalModules:[simulation,{translate:['value',translate]}]});
      const {warnings}=await session.importXML(source);
      if(warnings.length)throw Error('Невозможно отобразить все шаги симуляции.');
      const problem=validateProcess(session.getDefinitions()).find(item=>item.severity==='error');
      if(problem)throw Error(problem.scope+' · '+problem.message);
      const view=session.get('canvas');
      const fit=()=>view.zoom('fit-viewport','auto');
      zoomButtons[0].onclick=()=>view.zoom(Math.max(.1,view.zoom()/1.2));
      zoomButtons[1].onclick=()=>view.zoom(Math.min(4,view.zoom()*1.2));
      zoomButtons[2].onclick=fit;
      const actions=session.get('editorActions');
      actions.unregister('toggleTokenSimulation');
      actions.register('toggleTokenSimulation',finish);
      session.get('toggleMode').toggleMode(true);
      active=true;
      simulate.setAttribute('aria-pressed','true');
      simulate.textContent='■ Завершить симуляцию';
      const bus=session.get('eventBus'),progress=processProgress();
      const reset=()=>{feedback.textContent=progress.reset();};
      const report=enter=>({scope})=>{
        const text=progress.update(scope,enter);
        if(text)feedback.textContent=text;
      };
      bus.on(SCOPE_CREATE_EVENT,report(true));
      bus.on(SCOPE_DESTROYED_EVENT,report(false));
      bus.on(RESET_SIMULATION_EVENT,reset);
      reset();
      view.resized();
      if(host.clientWidth&&host.clientHeight)fit();
    }catch(error){
      finish();
      feedback.textContent=error.message||'Не удалось запустить симуляцию.';
    }finally{simulate.disabled=false;}
  }
  modeler.on('commandStack.changed',()=>{if(!active)clear();});
  $('dismiss').onclick=clear;
  validate.onclick=check;
  simulate.onclick=switchMode;
  validate.disabled=simulate.disabled=false;
}
