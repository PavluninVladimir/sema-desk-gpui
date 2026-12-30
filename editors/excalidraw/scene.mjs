// Чтение и запись без обращения к сети, файловой системе или истории браузера.
const types = new Set(['rectangle','diamond','ellipse','text','arrow','line','freedraw','image','frame','magicframe','embeddable','iframe']);
const object = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const idOK = id => typeof id === 'string' && id.length > 0 && !Object.hasOwn(Object.prototype,id);

export function readScene(raw) {
  let scene;
  try {
    if (typeof raw !== 'string') throw Error();
    scene = JSON.parse(raw);
  } catch { throw Error('Не удалось прочитать JSON рисунка.'); }
  if (!object(scene) || (scene.type !== undefined && scene.type !== 'excalidraw') ||
      (scene.version !== undefined && ![1,2].includes(scene.version)) ||
      !Array.isArray(scene.elements) || !object(scene.files ?? {}) || !object(scene.appState ?? {})) {
    throw Error('Ожидался файл Excalidraw версии 1 или 2.');
  }
  const files = scene.files ?? {};
  for (const [id,file] of Object.entries(files)) {
    if (!idOK(id) || !object(file) || id !== file.id || typeof file.dataURL !== 'string' ||
        !/^data:image\/(?:png|jpeg|jpg|gif|webp|avif|bmp|svg\+xml)(?:;[^,]*)?,.+/is.test(file.dataURL)) {
      throw Error('Вложение не встроено в рисунок или повреждено.');
    }
  }
  const seen = new Set();
  for (const el of scene.elements) {
    if (!object(el) || !idOK(el.id) || seen.has(el.id) || !types.has(el.type) ||
        ![el.x,el.y,el.width,el.height].every(Number.isFinite) ||
        (el.type === 'text' && typeof el.text !== 'string')) {
      throw Error('Не удалось распознать все элементы. Проверьте формат и идентификаторы.');
    }
    if (el.type === 'image' && !el.isDeleted && !Object.hasOwn(files,el.fileId)) {
      throw Error('В рисунке отсутствует файл изображения.');
    }
    seen.add(el.id);
  }
  return {...scene,files,appState:scene.appState ?? {}};
}

export function prepare(scene) {
  // Упрощённый шаблон Сёмы содержит только геометрию, текст и containerId.
  // Остальные параметры Excalidraw восстановит при открытии.
  const data = JSON.parse(JSON.stringify(scene));
  for (const element of data.elements) {
    if (element.type === 'text') {
      element.fontSize ??= 20;
      element.fontFamily ??= 5;
    }
  }
  // Импортируем оформление документа, не открываем диалоги или исходные инструменты.
  const {viewBackgroundColor,gridSize,gridStep,gridModeEnabled} = data.appState;
  return {elements:data.elements,files:data.files,appState:{viewBackgroundColor,gridSize,gridStep,gridModeEnabled},scrollToContent:true};
}

export function verifyElements(original, elements, opening) {
  const byID = new Map(elements.map(el=>[el.id,el]));
  if (byID.size !== elements.length) throw Error('В рисунке повторяются идентификаторы.');
  for (const source of original.elements) {
    if (source.isDeleted) continue;
    const target = byID.get(source.id);
    if (!target || target.type !== source.type || (opening && target.isDeleted)) {
      throw Error('Редактор не смог сохранить все элементы. Исходник остался без изменений.');
    }
  }
}

export function saveScene(original, all, local, files) {
  verifyElements(original,all,false);
  const old = new Map(original.elements.map(el=>[el.id,el]));
  const live = new Map(local.elements.map(el=>[el.id,el]));
  const elements = [];
  const attachments = {...original.files};
  for (const el of all) {
    if (!el.isDeleted && !live.has(el.id)) throw Error('Один из элементов не попал в экспорт.');
    const previous = old.get(el.id);
    // Сохраняем исходные вложения, включая неиспользуемые. Убираем лишь
    // изображение, которое человек сам удалил и больше нигде не использует.
    if (el.isDeleted && !previous?.isDeleted) {
      if (previous?.type === 'image') delete attachments[previous.fileId];
    } else {
      elements.push({...previous,...(el.isDeleted ? el : live.get(el.id))});
    }
    old.delete(el.id);
  }
  elements.push(...old.values());
  for (const element of elements) {
    if (element.type !== 'image' || !element.fileId) continue;
    const id = element.fileId;
    const file = local.files[id] ?? files[id] ?? original.files[id];
    if (file) attachments[id] = {...original.files[id],...file};
  }
  const output = {...original,type:'excalidraw',version:2,source:original.source || 'sema',
    elements,appState:{...original.appState,...local.appState},files:attachments};
  const data = JSON.stringify(output);
  readScene(data);
  return data;
}

export function checkSize(data, byteLimit) {
  const max = Number.isSafeInteger(byteLimit) && byteLimit >= 0 ? Math.min(byteLimit,131050) : 131050;
  const bytes = new TextEncoder().encode(data).length;
  if (bytes > max) {
    const size = n => (n/1024).toLocaleString('ru-RU',{maximumFractionDigits:1});
    throw Error('Рисунок занимает '+size(bytes)+' КиБ, на странице доступно '+size(max)+' КиБ. Уменьшите изображения или удалите лишние элементы.');
  }
}
