import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync, existsSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {Script} from 'node:vm';
import {readScene,prepare,saveScene,verifyElements,checkSize} from './scene.mjs';

const template = '{"type":"excalidraw","version":2,"source":"sema","elements":[{"id":"a","type":"rectangle","x":0,"y":0,"width":180,"height":80,"strokeColor":"#254dcc","backgroundColor":"transparent"},{"id":"t","type":"text","x":25,"y":25,"width":125,"height":26,"text":"Новый блок","fontSize":20,"containerId":"a"}],"appState":{},"files":{}}';
const file={id:'img',dataURL:'data:image/png;base64,iVBORw0KGgo=',mimeType:'image/png',created:1};
const image={id:'i',fileId:'img',type:'image',x:10,y:15,width:20,height:30};
function withImage() {
  const scene=readScene(template);
  scene.elements.push(image);
  scene.files.img=file;
  scene.files.spare={...file,id:'spare'};
  return scene;
}

test('Упрощённый шаблон Сёмы получает шрифт и сохраняет привязку текста',()=>{
  const original=readScene(template);
  const draft=prepare(original);
  assert.equal(draft.elements[1].fontFamily,5);
  assert.equal(draft.elements[1].containerId,'a');
  draft.elements[1].text='Готово';
  const next=readScene(saveScene(original,draft.elements,draft,{}));
  assert.equal(next.elements[1].text,'Готово');
  assert.equal(original.elements[1].text,'Новый блок');
});
test('Не заменяем исходный рисунок на повреждённый или частично загруженный',()=>{
  const scene=withImage();
  for(const raw of ['не JSON','[]','{}','{"type":"future","elements":[]}',JSON.stringify({...scene,files:{}}),
    JSON.stringify({...scene,files:{img:{...file,dataURL:'https://example.invalid/a.png'}}}),
    JSON.stringify({...scene,elements:[image,image]})])assert.throws(()=>readScene(raw));
  assert.throws(()=>verifyElements(scene,[image],true));
  assert.throws(()=>verifyElements(scene,[...scene.elements.slice(0,2),{...image,isDeleted:true}],true));
  assert.throws(()=>saveScene(scene,scene.elements,{...scene,elements:[image]},{}));
});
test('Изменение сцены сохраняет вложения, метаданные и добавленные элементы',()=>{
  const original=withImage();
  original.appState={gridSize:11};
  original.extra={theme:'test'};
  const elements=[...original.elements,{...image,id:'i2',fileId:'img2'}];
  const local={elements,appState:{viewBackgroundColor:'#fff'},files:{img2:{...file,id:'img2'}}};
  const next=readScene(saveScene(original,elements,local,original.files));
  assert.deepEqual(next.files,{...original.files,...local.files});
  assert.equal(next.elements.length,4);
  assert.deepEqual(next.extra,original.extra);
  assert.equal(next.appState.gridSize,11);
});
test('Удаление изображения высвобождает место, пока дубликат использует файл, он сохраняется',()=>{
  const original=withImage();
  const elements=original.elements.slice(0,2);
  const all=[...elements,{...image,isDeleted:true}];
  const without=readScene(saveScene(original,all,{elements,files:{}},original.files));
  assert.deepEqual(Object.keys(without.files),['spare']);
  const copy={...image,id:'copy'};
  const next=readScene(saveScene(original,[...all,copy],{elements:[...elements,copy],files:{}},original.files));
  assert.deepEqual(next.files,original.files);
});
test('Учитываем лимит страницы по числу байтов UTF-8',()=>{
  checkSize('я',2);
  assert.throws(()=>checkSize('я',1),/КиБ/);
  assert.throws(()=>checkSize('🟣',0),/КиБ/);
  checkSize('а'.repeat(65525));
  assert.throws(()=>checkSize('а'.repeat(65526)),/КиБ/);
});
test('В сборке единственный встроенный сценарий с проверенным хешем, локальные шрифты и запрет сети',()=>{
  const html=readFileSync('dist/index.html','utf8');
  const scripts=[...html.matchAll(/<script>([\s\S]*?)<\/script>/gi)];
  assert.equal(scripts.length,1);
  const js=scripts[0][1];
  new Script(js);
  const digest=createHash('sha256').update(js).digest('base64');
  assert.ok(html.includes("script-src 'sha256-"+digest+"'"));
  for (const name of ['connect-src','object-src','frame-src','base-uri','form-action']) assert.ok(html.includes(name+" 'none'"));
  assert.ok(!html.includes('https://esm.sh/'));
  // Внутри библиотеки есть строковые шаблоны iframe. Вставка iframe
  // отключена и в свойствах React, и политикой CSP.
  const markup=html.slice(0,scripts[0].index)+html.slice(scripts[0].index+scripts[0][0].length);
  assert.doesNotMatch(markup,/<(?:script|link) [^>]*(?:src|href)=["']https?:/i);
  const paths=new Set([...html.matchAll(/\.\/(fonts\/[\w./-]+\.woff2)/g)].map(m=>m[1]));
  assert.ok(paths.size>8);
  for(const path of paths)assert.ok(existsSync('dist/'+path),path);
});
