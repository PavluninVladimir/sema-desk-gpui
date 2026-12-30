import {parseDocument,isMap,isSeq,isScalar,visit} from 'yaml';

export const methods=['get','post','put','patch','delete','head','options','trace'];
function check(ok,message){if(!ok)throw Error(message);}
const keyOf=pair=>String(pair.key.value);
const pairFor=(map,key)=>map.items.find(pair=>keyOf(pair)===key);
const scalar=(obj,name)=>String(obj.get(name)??'');

// Preserve integer literals in JSON, including 64-bit example IDs.
function jsonText(node){
  if(isMap(node))return '{'+node.items.map(pair=>JSON.stringify(keyOf(pair))+':'+jsonText(pair.value)).join(',')+'}';
  if(isSeq(node))return '['+node.items.map(jsonText).join(',')+']';
  return typeof node.value==='bigint'||typeof node.value==='number'?node.source:JSON.stringify(node.value);
}
export function openAPI(raw){
  check(typeof raw==='string'&&raw.trim(),'Пустое описание API.');
  let json=false;
  try {JSON.parse(raw); json=true;}catch{}
  const doc=parseDocument(raw,{intAsBigInt:true,prettyErrors:false});
  check(!doc.errors.length&&!doc.warnings.length&&isMap(doc.contents),'Проверьте синтаксис JSON или YAML и повторы ключей.');
  visit(doc,{
    Alias(){throw Error('Для редактирования раскройте ссылки YAML (*).');},
    Pair(_,pair){check(isScalar(pair.key),'Поддерживаются только простые ключи YAML.');}
  });
  const version=String(doc.get('openapi')??''),legacy=doc.get('swagger')==='2.0';
  check(legacy||/^3\.\d+\.\d+/.test(version),'Поддерживаются OpenAPI 3.x и Swagger 2.0.');
  const info=doc.get('info'),paths=doc.get('paths');
  check(isMap(info)&&isMap(paths),'Для редактирования нужны разделы info и paths.');
  const allowed=legacy?methods.slice(0,-1):methods;
  let changed=false;
  function rows(){
    const result=[];
    for(const entry of paths.items){
      const path=keyOf(entry);
      if(!path.startsWith('/'))continue;
      check(isMap(entry.value),'Проверьте описание пути '+path);
      for(const pair of entry.value.items){
        const method=keyOf(pair);
        if(!allowed.includes(method))continue;
        const op=pair.value;
        check(isMap(op),'Проверьте метод '+method+' '+path);
        for(const name of ['summary','description'])check(!op.has(name)||typeof op.get(name)==='string','Проверьте текст '+name+' для '+path);
        const responses=op.get('responses');
        const params=[entry.value.get('parameters'),op.get('parameters')].filter(isSeq).flatMap(seq=>seq.items.filter(isMap));
        result.push({path,method,summary:scalar(op,'summary'),description:scalar(op,'description'),
          responses:isMap(responses)?responses.items.map(p=>[keyOf(p),isMap(p.value)?scalar(p.value,'description')||scalar(p.value,'$ref'):'']):[],
          parameters:params.map(p=>[scalar(p,'in'),scalar(p,'name')||scalar(p,'$ref')])});
      }
    }
    return result;
  }
  function update(row,fields){
    const path=fields.path.trim(),{method,summary,description}=fields;
    check(/^\/[^\s?#]*$/.test(path),'Путь должен начинаться с / и не содержать пробелы, ? или #.');
    check(allowed.includes(method),'Выберите метод.');
    const entry=pairFor(paths,row.path);
    check(entry&&entry.value.has(row.method),'Метод не найден.');
    check(path===row.path||!paths.has(path),'Этот путь уже существует. Выберите другой адрес.');
    check(method===row.method||!entry.value.has(method),'На этом пути уже есть такой метод.');
    const pair=pairFor(entry.value,row.method);
    if(path!==row.path){entry.key.value=path;changed=true;}
    if(method!==row.method){pair.key.value=method;changed=true;}
    for(const [name,value] of Object.entries({summary,description})){
      if(value===row[name])continue;
      changed=true;
      if(value)pair.value.set(doc.createNode(name),doc.createNode(value));else pair.value.delete(name);
    }
    return {path,method};
  }
  function add(path){
    if(!path){
      path='/new';
      for(let i=2;paths.has(path);i++)path='/new-'+i;
      paths.set(doc.createNode(path),doc.createNode({}));
    }
    const group=paths.get(path);
    check(isMap(group)&&!group.has('$ref'),'Выберите локальный путь без $ref.');
    const method=allowed.find(name=>!group.has(name));
    check(method,'Все методы этого пути уже заняты.');
    group.set(doc.createNode(method),doc.createNode({responses:{'200':{description:'OK'}}}));
    changed=true;
    return {path,method};
  }
  function save(limit=131050){
    const data=!changed?raw:json?jsonText(doc.contents):doc.toString({lineWidth:0});
    check(new TextEncoder().encode(data).length<=limit,'Превышен размер страницы. Сократите описание API.');
    if(json)JSON.parse(data);
    return data;
  }
  return {title:scalar(info,'title'),version:scalar(info,'version'),format:legacy?'Swagger 2.0':'OpenAPI '+version,
    description:scalar(info,'description'),allowed,rows,update,add,save};
}
