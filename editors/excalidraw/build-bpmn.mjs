import {build} from 'esbuild';
import {readFile,mkdir,writeFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';

const assets='node_modules/bpmn-js/dist/assets/';
const read=path=>readFile(path,'utf8');
const result=await build({
  entryPoints:['bpmn.mjs'],bundle:true,format:'iife',platform:'browser',target:'safari16',write:false,
  minify:true,legalComments:'inline',charset:'utf8'
});
const script=result.outputFiles[0].text.replace(/\r\n?/g,'\n');
const font=(await readFile(assets+'bpmn-font/font/bpmn.woff2')).toString('base64');
const glyphs=(await read(assets+'bpmn-font/css/bpmn.css')).replace(/@font-face\s*\{[^}]*\}/,
  "@font-face{font-family:'bpmn';src:url(data:font/woff2;base64,"+font+") format('woff2');font-weight:normal;font-style:normal}");
const license=await read('node_modules/bpmn-js/LICENSE');
const css=[await read('node_modules/bpmn-js-token-simulation/assets/css/bpmn-js-token-simulation.css'),await read('bpmn-tools.css'),await read('bpmn-links.css'),await read(assets+'diagram-js.css'),await read(assets+'bpmn-js.css'),glyphs,await read('editor.css'),
  '#header .zoom {padding:3px 8px;min-width:32px;font-size:19px} #header nav{gap:4px} #header #status:not(.error){min-width:125px} #editor{overflow:hidden}'].join('\n');
if (/<\/script/i.test(script)||/<\/style/i.test(css))throw Error('Недопустимый HTML в сборке BPMN');
const hash=createHash('sha256').update(script).digest('base64');
const actions=['undo:↶:Отменить действие','redo:↷:Повторить действие','minus:−:Уменьшить','plus:+:Увеличить','expand:Вписать:Вписать схему в окно'].map(item=>{
  const [id,icon,label]=item.split(':');
  return '<button type="button" class="'+(id==='expand'?'':'zoom')+'" id="'+id+'" title="'+label+'" aria-label="'+label+'" disabled>'+icon+'</button>';
}).join('');
const html=(await read('index.html')).replaceAll('Excalidraw','BPMN 2.0').replace('Открываю рисунок','Открываю схему')
  .replace('Действия с рисунком','Действия со схемой').replace(/<button id="expand".*?<\/button>/,actions)
  .replace('<main id="editor"></main>',`
    <div id="processTools">
      <button id="subprocess" disabled>＋ Подпроцесс</button>
      <button id="call">Вызов процесса</button>
      <button id="backProcess" hidden>← Назад</button>
      <button id="validate" disabled>Проверить</button>
      <button id="simulate" disabled aria-pressed="false">▷ Симуляция токенов</button>
      <span id="feedback" role="status"></span>
    </div>
    <div id="workspace">
      <main id="editor"></main>
      <aside id="issues" hidden><div><strong>Проверка процесса</strong><button id="dismiss" aria-label="Закрыть список">×</button></div><section id="findings"></section></aside>
    </div>`)
  .replace('__HASH__',hash).replace('__STYLE__',()=>css).replace('__SCRIPT__',()=>script)
  .replace('</html>',()=>'</html>\n<!--\n'+license+'\n-->\n');
await mkdir('dist/bpmn',{recursive:true});
await writeFile('dist/bpmn/index.html',html);
console.log('BPMN собран, HTML '+(Buffer.byteLength(html)/1048576).toFixed(1)+' МБ.');
