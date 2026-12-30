import {build} from 'esbuild';
import {readFile, mkdir, cp, writeFile, readdir} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {join} from 'node:path';

process.chdir(fileURLToPath(new URL('.',import.meta.url)));
const vendor = 'node_modules/@excalidraw/excalidraw/dist/prod';
const read = file=>readFile(file,'utf8');
// В Desktop и PWA язык редактора задан явно. Встраиваем русский
// перевод и английский для строк без перевода.
const langs=await readdir(join(vendor,'locales'));
const fallback=langs.find(name=>/^en-[A-Z0-9]+\.js$/.test(name));
if(!fallback||!langs.some(name=>name.startsWith('ru-RU-')))throw Error('Не найдены переводы Excalidraw');
let changed=0;
const result=await build({
  entryPoints:['editor.jsx'],bundle:true,format:'iife',platform:'browser',target:'safari16',write:false,
  conditions:['production'],minify:true,legalComments:'inline',charset:'utf8',
  define:{'process.env.NODE_ENV':'"production"','import.meta.url':'window.location.href'},
  banner:{js:"window.EXCALIDRAW_ASSET_PATH = new URL('.',document.baseURI).href;"},
  plugins:[{
    name:'offline-fonts',
    setup(esbuild){
      esbuild.onResolve({filter:/\/locales\/[^/]+\.js$/}, ({path,importer})=>{
        if(!importer.includes('/@excalidraw/excalidraw/')||path.includes('/ru-RU-'))return;
        return {path:join(process.cwd(),vendor,'locales',fallback)};
      });
      esbuild.onLoad({filter:/excalidraw\/dist\/prod\/chunk-.*\.js$/}, async ({path})=>{
        let contents=await read(path);
        // Локальный редактор не использует облачное хранилище Excalidraw.
        contents=contents.replace(/VITE_APP_FIREBASE_CONFIG:'[^']*'/g, "VITE_APP_FIREBASE_CONFIG:'{}'");
        contents=contents.replace(/VITE_APP_LIBRARY_BACKEND:"[^"]*"/g, 'VITE_APP_LIBRARY_BACKEND:""');
        // Версия 0.18.1 всегда добавляет URL esm.sh после собственного каталога.
        // Подменяем его локальным до сборки, не модифицируя node_modules.
        contents=contents.replace(/\x60https:\/\/esm\.sh\/[^\n]*?\/dist\/prod\/\x60/g,()=>{
          changed++;
          return 'window.EXCALIDRAW_ASSET_PATH';
        });
        return {contents,loader:'js'};
      });
    }
  }]
});
if(changed!==1)throw Error('Проверьте резервный адрес шрифтов в новой версии Excalidraw.');
const js = result.outputFiles[0].text.replace(/\r\n?/g,'\n');
if (/AIza[\w-]{35}|excalidraw-room-persistence/.test(js)) throw Error('В редактор попала облачная конфигурация Excalidraw.');
const css = await read(join(vendor,'index.css'))+'\n'+await read('editor.css');
if (/<\/script/i.test(js)||/<\/style/i.test(css)||js.includes('https://esm.sh/')) throw Error('В сборке обнаружен недопустимый внешний ресурс или HTML.');
const digest = createHash('sha256').update(js).digest('base64');
const html = (await read('index.html')).replace('__HASH__',digest).replace('__STYLE__',()=>css).replace('__SCRIPT__',()=>js);
await mkdir('dist',{recursive:true});
await cp(join(vendor,'fonts'),'dist/fonts',{recursive:true});
await writeFile('dist/index.html',html);
console.log('Excalidraw для Desk собран, HTML '+(Buffer.byteLength(html)/1048576).toFixed(1)+' МБ.');

await import('./build-bpmn.mjs');

await import('./build-swagger.mjs');
