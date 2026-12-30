import React from 'react';
import {createRoot} from 'react-dom/client';
import {Excalidraw, MainMenu, serializeAsJSON} from '@excalidraw/excalidraw';
import {readScene,prepare,verifyElements,saveScene,checkSize} from './scene.mjs';

const $ = id=>document.getElementById(id);
const editor=$('editor'), status=$('status'), save=$('save'), cancel=$('cancel'), expand=$('expand');
let original,api,active=false,busy=false,closed=false,failed=false;

function report(message,error=false){
  status.textContent=message;
  status.classList.toggle('error',error);
}
function fail(message) {
  failed=true;
  save.disabled=true;
  editor.inert=true;
  report(message + ' Закройте редактор кнопкой «Отмена».',true);
}
function send(message) {
  const bridge=window.webkit?.messageHandlers?.sema;
  if (!bridge || typeof bridge.postMessage !== 'function') throw Error('Нет связи с приложением Сёма.');
  bridge.postMessage(message);
  closed=true;
  cancel.disabled=save.disabled=true;
}
cancel.onclick=()=>{
  if (closed) return;
  try { send({type:'cancel'}); } catch {report('Нет связи с приложением. Закройте окно редактора.',true);}
};
function full() {
  const on=!!document.fullscreenElement || document.body.classList.contains('expanded');
  expand.setAttribute('aria-pressed',String(on));
  expand.textContent=on?'Вернуться':'На весь экран';
}
expand.onclick=async()=>{
  if (document.fullscreenElement) await document.exitFullscreen();
  else if (document.fullscreenEnabled) {
    try { await document.documentElement.requestFullscreen(); }
    catch { document.body.classList.toggle('expanded'); }
  } else document.body.classList.toggle('expanded');
  full();
};
document.addEventListener('fullscreenchange',full);
// Оставляем локальную работу с текстом и ссылками. Переходы по ссылкам
// документа и внешние окна запрещены, даже если сеть включена.
window.open=()=>null;
document.addEventListener('click',e=>{if(e.target.closest?.('a[href]')) e.preventDefault();},true);
document.addEventListener('keydown',e=>{
  if ((e.metaKey||e.ctrlKey) && e.key.toLowerCase()==='s'){
    e.preventDefault();e.stopPropagation();save.click();
  }
  if (e.key==='Escape' && document.body.classList.contains('expanded')){
    document.body.classList.remove('expanded');full();
  }
},true);

async function commit(){
  if (!active||busy||closed||failed) return;
  busy=true;
  save.disabled=true;
  report('Подготовка рисунка…');
  try {
    document.activeElement?.blur();
    await new Promise(resolve=>{
      // WebKit останавливает кадры при сворачивании окна.
      const timer=setTimeout(resolve,200);
      requestAnimationFrame(()=>requestAnimationFrame(()=>{clearTimeout(timer);resolve();}));
    });
    if (closed||failed) return;
    if (api.getAppState().editingTextElement) throw Error('Завершите ввод текста на холсте и повторите сохранение.');
    const elements=api.getSceneElementsIncludingDeleted();
    const files=api.getFiles();
    const local=JSON.parse(serializeAsJSON(elements,api.getAppState(),files,'local'));
    const data=saveScene(original,elements,local,files);
    checkSize(data,window.semaLimit ?? 131050);
    editor.inert=true;
    if (!closed&&!failed) send({type:'save',data});
  } catch (error) {
    report(error.message || 'Рисунок не сохранён. Повторите попытку.',true);
  } finally {
    busy=false;
    save.disabled=closed||failed;
    editor.inert=closed||failed;
  }
}
save.onclick=commit;

class Boundary extends React.Component {
  state={error:false};
  static getDerivedStateFromError(){return {error:true};}
  componentDidCatch(){fail('Не удалось отобразить рисунок.');}
  render(){return this.state.error?null:this.props.children;}
}
function checkReady(){
  if (failed||active||!api||api.getAppState().isLoading) return;
  try {
    verifyElements(original,api.getSceneElementsIncludingDeleted(),true);
    active=true;
    save.disabled=false;
    report('');
  } catch(error) {fail(error.message);}
}
window.semaOpen=raw=>{
  if (original || closed || failed) return false;
  try {
    original=readScene(raw);
    const initialData=prepare(original);
    createRoot(editor).render(<Boundary>
      <Excalidraw initialData={initialData} langCode="ru-RU"
        excalidrawAPI={value=>{api=value;}} onChange={checkReady}
        aiEnabled={false} validateEmbeddable={false} renderEmbeddable={()=>null}
        onLinkOpen={(_,event)=>event.preventDefault()}
        UIOptions={{canvasActions:{export:false,saveToActiveFile:false,saveAsImage:false,loadScene:false,toggleTheme:false}}}>
        <MainMenu>
          <MainMenu.DefaultItems.SearchMenu/>
          <MainMenu.DefaultItems.ChangeCanvasBackground/>
          <MainMenu.DefaultItems.ClearCanvas/>
        </MainMenu>
      </Excalidraw>
    </Boundary>);
    setTimeout(()=>{if (!active && !closed && !failed)fail('Редактор не смог открыть рисунок.');},12000);
    return true;
  } catch(error) { fail(error.message);return false; }
};
