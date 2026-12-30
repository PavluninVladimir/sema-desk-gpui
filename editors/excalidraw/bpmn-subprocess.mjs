const command = 'sema.createSubprocess';
const installed = new WeakSet();

function container(root, selected) {
  // A collapsed subprocess has its own plane. Its root, unlike the collapsed
  // shape on the parent plane, is a valid destination for new flow elements.
  if (!root || root.type !== 'bpmn:Collaboration') return root;
  const pools = root.children.filter(el =>
    el.type === 'bpmn:Participant' && el.businessObject.processRef && !el.collapsed);
  for (let el = selected[0]; el; el = el.parent) {
    if (pools.includes(el)) return el;
    if (el.type === 'bpmn:Participant') return null;
  }
  return pools.length === 1 ? pools[0] : null;
}

function position(parent) {
  const x = Number.isFinite(parent.x) ? parent.x + 64 : 100;
  const y = Number.isFinite(parent.y) ? parent.y + 44 : 100;
  let right = x;
  for (const shape of parent.children) {
    if (shape.type === 'bpmn:Lane' || !Number.isFinite(shape.x) || !Number.isFinite(shape.width)) continue;
    right = Math.max(right, shape.x + shape.width + 54);
  }
  return {x: right, y, width: 400, height: 200};
}

function create(modeling, context) {
  const {parent} = context;
  const sub = modeling.createShape(
    {type: 'bpmn:SubProcess', isExpanded: true}, position(parent), parent);
  modeling.updateLabel(sub, 'Подпроцесс');
  const child = (type, name, dx) => {
    const node = modeling.createShape({type}, {x: sub.x + dx, y: sub.y + 95},
      sub, {autoResize: false});
    modeling.updateLabel(node, name);
    return node;
  };
  const start = child('bpmn:StartEvent', 'Начало', 60);
  const task = child('bpmn:Task', 'Задача', 200);
  const end = child('bpmn:EndEvent', 'Конец', 340);
  modeling.connect(start, task, {type: 'bpmn:SequenceFlow'});
  modeling.connect(task, end, {type: 'bpmn:SequenceFlow'});
  context.shape = sub;
}

// Modeler already owns the drilldown overlays and breadcrumbs. Switching the
// canvas root via its API also preserves each plane's zoom and scroll position.
export function installSubprocesses(modeler, button) {
  const canvas = modeler.get('canvas');
  const registry = modeler.get('elementRegistry');
  const selection = modeler.get('selection');
  const stack = modeler.get('commandStack');
  const modeling = modeler.get('modeling');
  const target = () => container(canvas.getRootElement(), selection.get());
  const focus = id => {
    const element = registry.get(id);
    const root = element && canvas.findRoot(element);
    if (!root) return false;
    if (root !== canvas.getRootElement()) canvas.setRootElement(root);
    if (root !== element) {
      canvas.scrollToElement(element, 48);
      selection.select(element);
    }
    return true;
  };

  if (!installed.has(stack)) {
    // All modeling operations, including label shapes and BPMNDI updates,
    // become one undo step. Redo replays them without calling preExecute.
    stack.register(command, {preExecute: context => create(modeling, context)});
    installed.add(stack);
  }
  const update = () => {
    button.disabled = !target();
    button.title = button.disabled
      ? 'Выберите развёрнутый пул для подпроцесса'
      : 'Добавить подпроцесс с началом, задачей и концом';
  };
  modeler.on(['selection.changed', 'root.set', 'commandStack.changed'], update);
  update();
  button.onclick = () => {
    const parent = target();
    if (!parent) return;
    modeler.get('directEditing').complete();
    const context = {parent};
    stack.execute(command, context);
    focus(context.shape.id);
  };
  return focus;
}
