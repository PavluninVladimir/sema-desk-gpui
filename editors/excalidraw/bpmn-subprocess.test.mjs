import test from 'node:test';
import assert from 'node:assert/strict';
import CommandStack from 'diagram-js/lib/command/CommandStack.js';
import EventBus from 'diagram-js/lib/core/EventBus.js';
import {installSubprocesses} from './bpmn-subprocess.mjs';

// Real command grouping/undo, with an in-memory canvas in place of WebKit.
function setup(root = {id: 'main', type: 'bpmn:Process', children: []}) {
  const events = new EventBus();
  const stack = new CommandStack(events);
  const elements = new Map();
  let current = root, selected = [], counter = 0, scrolled;
  const canvas = {
    getRootElement: () => current,
    setRootElement(r) { current = r; events.fire('root.set', {element:r}); },
    findRoot(element) {
      while (element.parent) element = element.parent;
      return element;
    },
    scrollToElement(el) {
      assert.equal(canvas.findRoot(el), current);
      scrolled = el;
    }
  };
  const selection = {
    get: () => selected,
    select(el) { selected = [el]; events.fire('selection.changed'); }
  };
  stack.register('add', {
    execute({el}) { elements.set(el.id,el); el.parent.children.push(el); },
    revert({el}) { elements.delete(el.id); assert.equal(el.parent.children.pop(),el); }
  });
  const add = (obj,parent) => {
    const el = {id: 'item-' + (++counter), parent, children: [], ...obj};
    stack.execute('add',{el});
    return el;
  };
  const modeling = {
    createShape(attrs,bounds,parent) { return add({...attrs,...bounds},parent); },
    updateLabel(el,name) { el.name = name; },
    connect(source,target,attrs) {
      assert.equal(source.parent, target.parent);
      return add({...attrs,source,target},source.parent);
    }
  };
  const services = {modeling,canvas,selection,commandStack:stack,elementRegistry:elements,
    directEditing:{complete(){}}};
  const button = {};
  const focus = installSubprocesses({
    get: key => services[key], on: events.on.bind(events)
  },button);
  return {root,stack,button,focus,selection,canvas,elements,scrolled:()=>scrolled};
}

test('Вложенный маршрут добавляется, отменяется и возвращается одной командой',()=>{
  const {root,button,stack,selection,elements} = setup();
  button.onclick();
  const [sub] = root.children;
  assert.equal(sub.type,'bpmn:SubProcess');
  assert.equal(sub.isExpanded,true);
  assert.equal(selection.get()[0],sub);
  assert.deepEqual(sub.children.map(el=>el.type),[
    'bpmn:StartEvent','bpmn:Task','bpmn:EndEvent','bpmn:SequenceFlow','bpmn:SequenceFlow'
  ]);
  const [start,task,end,first,second] = sub.children;
  assert.equal(first.source,start);
  assert.equal(first.target,task);
  assert.equal(second.source,task);
  assert.equal(second.target,end);
  assert.ok(sub.x < start.x && start.x < task.x && task.x < end.x && end.x < sub.x+sub.width);
  stack.undo();
  assert.equal(elements.size,0);
  assert.equal(stack.canUndo(),false);
  stack.redo();
  assert.equal(elements.size,6);
  assert.equal(root.children[0],sub);
  button.onclick();
  assert.ok(root.children[1].x > sub.x + sub.width);
});

test('Переход к вложенному элементу переключает плоскость до прокрутки',()=>{
  const {root,canvas,focus,elements,button,scrolled,selection} = setup();
  const inner = {type:'bpmn:SubProcess',id:'sub_plane',children:[]};
  const nested = {id:'deep',parent:inner};
  const outer = {id:'outer',parent:root};
  elements.set(nested.id,nested);
  elements.set(outer.id,outer);
  assert.equal(focus('deep'),true);
  assert.equal(canvas.getRootElement(),inner);
  assert.equal(selection.get()[0],nested);
  assert.equal(scrolled(),nested);
  button.onclick();
  assert.equal(inner.children.length,1);
  assert.equal(focus('missing'),false);
  assert.equal(canvas.getRootElement(),inner);
  assert.equal(focus('outer'),true);
  assert.equal(canvas.getRootElement(),root);
});

test('На схеме с несколькими пулами требуется выбрать участника',()=>{
  const pool = () => ({type:'bpmn:Participant',businessObject:{processRef:{}},children:[],x:80,y:50});
  const first = pool(), second = pool();
  const {button,selection} = setup({type:'bpmn:Collaboration',children:[first,second]});
  assert.equal(button.disabled,true);
  selection.select({parent:second});
  assert.equal(button.disabled,false);
  button.onclick();
  assert.equal(first.children.length,0);
  assert.equal(second.children[0].type,'bpmn:SubProcess');
});
