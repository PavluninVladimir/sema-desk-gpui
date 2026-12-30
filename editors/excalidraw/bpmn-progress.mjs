export function processProgress(){
  const running=new Set()
  let nested=0
  return {
    reset(){
      running.clear()
      nested=0
      return 'Нажмите ▶ у начального события. Пробел — пауза.'
    },
    update(scope,enter){
      const {element,completed}=scope
      const child=element.type==='bpmn:SubProcess'
      if(!child&&!['bpmn:Process','bpmn:Participant'].includes(element.type))return
      if(enter){
        if(!running.size)nested=0
        running.add(scope)
      }else if(!running.delete(scope))return
      if(child){
        const name=element.businessObject?.name||'Подпроцесс'
        if(enter)return 'Вход в подпроцесс · '+name
        if(!completed)return 'Подпроцесс отменён · '+name
        nested++
        return 'Возврат из подпроцесса · '+name
      }
      if(enter||running.size)return 'Выполняется процесс · Пробел — пауза'
      if(!completed)return 'Процесс отменён'
      return 'Процесс завершён'+(nested?' · Возвратов из подпроцессов — '+nested:'')
    }
  }
}
