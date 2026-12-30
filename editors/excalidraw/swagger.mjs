import {openAPI} from './swagger-model.mjs';

const $=id=>document.getElementById(id);
let api,current,closed=false,opened=false;
function status(text='',error=false){
  $('status').textContent=text;
  $('status').classList.toggle('error',error);
}
function action(fn){
  if(closed)return;
  try {status();fn();}catch(e){status(e.message,true);}
}
function send(message){
  const bridge=window.webkit?.messageHandlers?.sema;
  if(!bridge?.postMessage)throw Error('Нет связи с приложением Сёма.');
  bridge.postMessage(message);
  closed=true;
  $('save').disabled=$('cancel').disabled=true;
  $('editor').inert=true;
}
function element(tag,text){
  const node=document.createElement(tag);
  node.textContent=text;
  return node;
}
function flush(){
  if(!current)return;
  const updated=api.update(current,{path:$('path').value,method:$('method').value,
    summary:$('summary').value,description:$('description').value});
  // A failed save or add leaves the edited operation in memory for retry.
  current={...current,...updated,summary:$('summary').value,description:$('description').value};
  return current;
}
function detail(title,items){
  if(!items.length)return;
  const list=element('dl','');
  for(const [label,value] of items)list.append(element('dt',label),element('dd',value));
  $('details').append(element('h2',title),list);
}
function show(index){
  const rows=api.rows();
  current=rows[index];
  $('list').replaceChildren();
  $('form').hidden=!current;
  $('empty').hidden=!!current;
  rows.forEach((row,i)=>{
    const button=element('button','');
    button.setAttribute('aria-pressed',String(i===index));
    const badge=element('span',row.method.toUpperCase());
    badge.className=row.method;
    button.append(badge,element('code',row.path),element('small',row.summary));
    button.onclick=()=>action(()=>{flush();show(i);});
    $('list').append(button);
  });
  if(!current)return;
  for(const name of ['path','method','summary','description'])$(name).value=current[name];
  $('hint').hidden=rows.filter(row=>row.path===current.path).length<2;
  $('details').replaceChildren();
  detail('Параметры',current.parameters);
  detail('Ответы',current.responses);
  $('list').querySelector('[aria-pressed=true]').scrollIntoView({block:'nearest'});
}
function add(same){
  action(()=>{
    const row=flush();
    const next=api.add(same?row.path:undefined);
    show(api.rows().findIndex(r=>r.path===next.path&&r.method===next.method));
    $(same?'method':'path').focus();
    if(!same)$('path').select();
  });
}
function render(){
  $('editor').innerHTML=`
    <aside><h1 id="title"></h1><p id="version"></p><p id="intro"></p>
      <button id="add">＋ Новый путь</button><nav id="list" aria-label="Методы API"></nav></aside>
    <section><p id="empty">Методов пока нет. Добавьте первый путь.</p>
      <div id="form"><div class="line"><label>Метод<select id="method"></select></label>
      <label>Путь<input id="path" spellcheck="false"></label></div>
      <p id="hint">Изменение пути затронет все его методы.</p>
      <label>Название<input id="summary"></label>
      <label>Описание<textarea id="description" rows="5"></textarea></label>
      <button id="addMethod">＋ Метод для этого пути</button><div id="details"></div></div></section>`;
  $('title').textContent=api.title||'API';
  $('intro').textContent=api.description;
  $('version').textContent=[api.format,api.version].filter(Boolean).join(' · ');
  for(const method of api.allowed)$('method').add(new Option(method.toUpperCase(),method));
  $('add').onclick=()=>add(false);
  $('addMethod').onclick=()=>add(true);
  show(0);
  $('save').disabled=false;
}
$('cancel').onclick=()=>action(()=>send({type:'cancel'}));
$('save').onclick=()=>action(()=>{
  flush();
  send({type:'save',data:api.save(window.semaLimit??131050)});
});
document.addEventListener('keydown',e=>{
  if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='s'){
    e.preventDefault();
    $('save').click();
  }
});
window.semaOpen=raw=>{
  if(opened||closed)return false;
  opened=true;
  action(()=>{api=openAPI(raw);render();});
  return !$('save').disabled;
};
