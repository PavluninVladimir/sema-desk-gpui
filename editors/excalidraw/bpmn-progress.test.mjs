import test from 'node:test'
import assert from 'node:assert/strict'
import {processProgress} from './bpmn-progress.mjs'
test('Возврат учитывается только для завершённого вызова и не переносится в новый запуск',()=>{
 const progress=processProgress()
 const parent={element:{type:'bpmn:Process'},completed:true}
 const child={element:{type:'bpmn:SubProcess',businessObject:{name:'Заявка'}},completed:true}
 progress.update(parent,true)
 assert.match(progress.update(child,true),/Вход.*Заявка/)
 assert.match(progress.update(child,false),/Возврат.*Заявка/)
 assert.equal(progress.update(child,false),undefined)
 assert.match(progress.update(parent,false),/завершён.*1/)
 progress.update(parent,true)
 child.completed=false
 progress.update(child,true)
 assert.match(progress.update(child,false),/отменён/)
 assert.equal(progress.update(parent,false),'Процесс завершён')
 progress.reset()
 assert.equal(progress.update(parent,false),undefined)
})
