import test from 'node:test';
import assert from 'node:assert/strict';
import {parse} from 'yaml';
import {readFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {openAPI} from './swagger-model.mjs';

const raw=JSON.stringify({openapi:'3.1.0',info:{title:'Сёма',version:'1.0'},paths:{
  '/tasks':{parameters:[{in:'header',name:'user'}],get:{summary:'Задачи',responses:{'200':{description:'OK'}},
    'x-unknown':[true,null,'Сёма',-0.05]},delete:{}},'/users':{post:{}}},components:{schemas:{User:{type:'string'}}}});
test('OpenAPI сохраняет расширения, соседние методы и параметры при переименовании пути',()=>{
  const api=openAPI(raw);
  assert.equal(api.save(),raw);
  const [row]=api.rows();
  assert.deepEqual(row.parameters,[['header','user']]);
  assert.deepEqual(row.responses,[['200','OK']]);
  api.update(row,{path:'/todo',method:'post',summary:'Добавить',description:'Новая задача'});
  const expected=JSON.parse(raw);
  const old=expected.paths['/tasks'];
  old.post={...old.get,summary:'Добавить',description:'Новая задача'};
  delete old.get;
  expected.paths['/todo']=old;
  delete expected.paths['/tasks'];
  assert.deepEqual(JSON.parse(api.save()),expected);
});
test('Swagger YAML сохраняет комментарии и ссылки без загрузки',()=>{
  const yaml=`swagger: "2.0"
info: { title: Лента, version: "2" }
paths:
  /feed:
    get:
      # ответ
      responses:
        '200':
          $ref: https://example.org/responses
      x-example: 9223372036854775807
`;
  const api=openAPI(yaml),[row]=api.rows();
  assert.equal(api.allowed.includes('trace'),false);
  api.update(row,{...row,method:'put',summary:'Описание: лента',description:'строка 1\nстрока 2'});
  const text=api.save();
  assert.match(text,/# ответ/);
  assert.match(text,/9223372036854775807/);
  assert.equal(parse(text).paths['/feed'].put.responses['200'].$ref,'https://example.org/responses');
  assert.equal(openAPI(text).rows()[0].description,'строка 1\nстрока 2');
});
test('Новые пути и методы доступны для повторного редактирования',()=>{
  const api=openAPI(raw);
  const {path}=api.add();
  api.add(path);
  const row=api.rows().find(r=>r.path===path);
  api.update(row,{...row,path:'/example',summary:'Пример'});
  assert.deepEqual(JSON.parse(api.save()).paths['/example'].get,{summary:'Пример',responses:{'200':{description:'OK'}}});
});
test('Конфликт не меняет исходный документ, лимит учитывает UTF-8',()=>{
  const api=openAPI(raw),[row]=api.rows();
  for(const change of [{path:'/users'},{method:'delete'},{path:'invalid'}])assert.throws(()=>api.update(row,{...row,...change}));
  assert.equal(api.save(),raw);
  assert.throws(()=>api.save(Buffer.byteLength(raw)-1));
  assert.equal(api.save(Buffer.byteLength(raw)),raw);
  for(const invalid of ['{}','openapi: 3.0.0\ninfo: {}\npaths: {}\npaths: {}','[broken'])assert.throws(()=>openAPI(invalid));
});
test('Автономная сборка Swagger запрещает сеть, не подгружает скрипты',async()=>{
  const html=await readFile('dist/swagger/index.html','utf8');
  assert.match(html,/connect-src 'none'/);
  assert.doesNotMatch(html,/<script src=/);
  const script=html.match(/<script>([\s\S]*)<\/script>/)[1];
  assert.ok(html.includes('sha256-'+createHash('sha256').update(script).digest('base64')));
});
test('После превышения лимита изменённый метод можно сократить и отправить повторно',()=>{
  const api=openAPI(raw);
  const updated=api.update(api.rows()[0],{path:'/retry',method:'patch',summary:'Обновить',description:'Б'.repeat(700)});
  assert.throws(()=>api.save(1024));
  const row=api.rows().find(r=>r.path===updated.path&&r.method===updated.method);
  api.update(row,{...row,description:'Кратко'});
  assert.equal(JSON.parse(api.save(1024)).paths['/retry'].patch.description,'Кратко');
});
