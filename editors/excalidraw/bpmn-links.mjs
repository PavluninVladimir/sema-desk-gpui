const callType='bpmn:CallActivity';
const selectedCall=selection=>selection.length===1&&selection[0].type===callType?selection[0]:null;

function parentFor(root,selection){
  for(let shape=selection[0];shape;shape=shape.parent){
    if(shape.type==='bpmn:Participant')return shape.businessObject.processRef&&!shape.collapsed?shape:null;
    if(shape.type==='bpmn:SubProcess'&&!shape.collapsed)return shape;
  }
  if(root.type!=='bpmn:Collaboration')return root;
  const pools=root.children.filter(s=>s.type==='bpmn:Participant'&&s.businessObject.processRef&&!s.collapsed);
  return pools.length===1?pools[0]:null;
}

function applyLink(modeler,process){
  const selection=modeler.get('selection'),canvas=modeler.get('canvas'),modeling=modeler.get('modeling');
  const current=selectedCall(selection.get());
  const properties={calledElement:process.key,name:process.name||process.title||process.key};
  if(current){
    modeling.updateProperties(current,properties);
    return;
  }
  const parent=parentFor(canvas.getRootElement(),selection.get());
  if(!parent)throw Error('Выберите развёрнутый пул для нового вызова.');
  const businessObject=modeler.get('bpmnFactory').create(callType,properties);
  // Supply the reference at creation so one undo removes the whole call.
  let x=(parent.x??0)+130;
  const y=(parent.y??0)+90;
  for(const s of parent.children){
    if(s.type!=='bpmn:Lane'&&Number.isFinite(s.x)&&Number.isFinite(s.width))x=Math.max(x,s.x+s.width+116);
  }
  const shape=modeling.createShape({type:callType,businessObject},{x,y},parent);
  canvas.scrollToElement(shape,48);
  selection.select(shape);
}

export function installLinks(modeler,button,go){
  const selection=modeler.get('selection');
  const catalog=new Map();
  for(const item of window.semaProcesses??[]){
    if(typeof item?.key==='string'&&/^sema_.+_.+$/.test(item.key))catalog.set(item.key,item);
  }
  const dialog=document.createElement('dialog');
  dialog.id='processPicker';
  dialog.setAttribute('aria-labelledby','processPickerHeading');
  dialog.innerHTML=`
    <h2 id="processPickerHeading">Вызов процесса</h2>
    <label for="processChoice">Проект · Страница · Процесс</label>
    <select id="processChoice"></select>
    <p role="status"></p>
    <footer><button type="button" id="processCancel">Отмена</button>
    <button type="button" id="processApply">Добавить вызов</button></footer>`;
  document.body.append(dialog);
  const choice=dialog.querySelector('select'),apply=dialog.querySelector('#processApply');
  const message=dialog.querySelector('p');
  const open=document.createElement('button');
  open.id='openProcess';
  open.type='button';
  open.textContent='Открыть ↗';
  const unavailable=document.createElement('small');
  unavailable.id='processUnavailable';
  unavailable.setAttribute('role','status');
  button.after(open,unavailable);
  const label=process=>[process.project,process.title,process.name].filter(Boolean).join(' · ')||process.key;
  for(const item of catalog.values())choice.add(new Option(label(item),item.key));
  let running=false;

  function refresh(){
    const current=selectedCall(selection.get());
    const target=catalog.get(current?.businessObject.calledElement);
    button.disabled=running;
    button.title=current?'Изменить вызываемый процесс':'Добавить вызов процесса';
    open.hidden=running||!current||!target;
    open.disabled=open.hidden;
    open.title=target?label(target):'';
    unavailable.hidden=running||!current||!!target;
    unavailable.textContent=unavailable.hidden?'':'Процесс недоступен. Выберите другой вызов.';
  }
  button.onclick=()=>{
    if(running)return;
    modeler.get('directEditing').complete();
    const current=selectedCall(selection.get());
    const key=current?.businessObject.calledElement;
    choice.value=catalog.has(key)?key:catalog.keys().next().value??'';
    apply.textContent=current?'Изменить вызов':'Добавить вызов';
    apply.disabled=choice.disabled=!catalog.size;
    message.textContent=!catalog.size?'Нет доступных процессов. Создайте другую схему BPMN или проверьте доступ.':
      current&&!catalog.has(key)?'Прежний процесс недоступен. Выберите замену.':'';
    dialog.showModal();
  };
  dialog.querySelector('#processCancel').onclick=()=>dialog.close();
  dialog.addEventListener('keydown',e=>e.stopPropagation());
  apply.onclick=()=>{
    if(running||!dialog.open||!catalog.has(choice.value))return;
    try{
      applyLink(modeler,catalog.get(choice.value));
      dialog.close();
      refresh();
    }catch(error){message.textContent=error.message||'Не удалось добавить вызов.';}
  };
  open.onclick=async()=>{
    const key=selectedCall(selection.get())?.businessObject.calledElement;
    if(running||open.disabled||!catalog.has(key))return;
    open.disabled=true;
    try{
      modeler.get('directEditing').complete();
      await go(key);
      refresh();
    }catch{
      refresh();
      unavailable.textContent='Не удалось открыть процесс. Проверьте доступ.';
      unavailable.hidden=false;
    }
  };
  modeler.on(['selection.changed','commandStack.changed','root.set'],refresh);
  modeler.on('tokenSimulation.toggleMode',({active})=>{
    running=active;
    if(active&&dialog.open)dialog.close();
    refresh();
  });
  modeler.on('diagram.destroy',()=>{dialog.remove();open.remove();unavailable.remove();});
  refresh();
}

// Keep the jump visible even before the user selects the call.
export function installCallLinks(modeler,go){
  const registry=modeler.get('elementRegistry'),overlays=modeler.get('overlays');
  const catalog=new Map((window.semaProcesses??[]).map(p=>[p.key,p]));
  function render(){
    overlays.remove({type:'sema-link'});
    for(const node of registry.filter(el=>el.type===callType&&!el.labelTarget)){
      const key=node.businessObject.calledElement;
      const item=catalog.get(key);
      const button=document.createElement('button');
      button.type='button';
      button.className='callJump';
      button.textContent=item?'Открыть ↗':'Нет связи';
      button.title=item?'Сохранить и открыть · '+item.title:'Выделите блок и выберите «Вызов процесса»';
      button.disabled=!item;
      button.onmousedown=e=>e.stopPropagation();
      button.onclick=e=>{
        e.stopPropagation();
        if(item)go(key);
      };
      overlays.add(node,'sema-link',{position:{bottom:-6,left:4},html:button,show:{minZoom:.45}});
    }
  }
  modeler.on('commandStack.changed',render);
  render();
}
