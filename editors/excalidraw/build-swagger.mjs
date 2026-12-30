import {build} from 'esbuild';
import {readFile,mkdir,writeFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';

const read=path=>readFile(path,'utf8');
const result=await build({entryPoints:['swagger.mjs'],bundle:true,format:'iife',platform:'browser',target:'safari16',write:false,
  minify:true,legalComments:'inline',charset:'utf8'});
const script=result.outputFiles[0].text.replace(/\r\n?/g,'\n');
const css=await read('editor.css')+'\n'+await read('swagger.css');
if (/<\/script/i.test(script)||/<\/style/i.test(css))throw Error('Недопустимый HTML в сборке Swagger');
const hash=createHash('sha256').update(script).digest('base64');
const html=(await read('index.html')).replaceAll('Excalidraw','Swagger').replace('Открываю рисунок','Открываю описание API')
  .replace('Действия с рисунком','Действия с описанием API').replace(/<button id="expand".*?<\/button>/,'')
  .replace('__HASH__',hash).replace('__STYLE__',()=>css).replace('__SCRIPT__',()=>script);
await mkdir('dist/swagger',{recursive:true});
await writeFile('dist/swagger/index.html',html);
console.log('Swagger собран, HTML '+(Buffer.byteLength(html)/1048576).toFixed(1)+' МБ.');
