//! Проверка со своей сборкой ядра. Не запускается обычным cargo test.
//! Нужны новый SEMA_DESK_DATA, тестовый SEMA_DESK_KEY и SEMA_DESK_SERVER.
use super::{PID_FILE, start};
use crate::api::{ActionRequest, Client, Fetched};
use anyhow::{Result, ensure};
use std::env;

#[test]
#[ignore = "требуются отдельная сборка сервера и временный профиль"]
fn isolated_restart() -> Result<()> {
    for name in [
        "SEMA_DESK_SERVER",
        "SEMA_DESK_KEY",
        "SEMA_DESK_DATA",
        "SEMA_DESK_LINK",
    ] {
        ensure!(
            env::var(name).is_ok_and(|v| !v.trim().is_empty()),
            "не задано {name}"
        );
    }
    let profile = crate::spaces::Home::locate()?.profile(crate::spaces::LOCAL);
    let dir = profile.data.clone();
    ensure!(
        !dir.exists() && dir.parent().is_some_and(|p| p.is_dir()),
        "нужен новый каталог данных"
    );
    std::fs::create_dir(&dir)?;
    if env::var("SEMA_DESK_LINK")? == "port" {
        // Между выбором свободного порта и bind его может занять другой процесс.
        let occupied = std::net::TcpListener::bind("127.0.0.1:0")?;
        let port = occupied.local_addr()?.port();
        let launch = super::launch(
            &super::server_binary()?,
            &dir,
            &env::var("SEMA_DESK_KEY")?,
            super::Endpoint::Port(port),
        );
        ensure!(
            matches!(launch, Err(super::Fail::Exited(_))),
            "занятый порт не привёл к явному отказу"
        );
        ensure!(
            !dir.join(PID_FILE).exists(),
            "после отказа остался PID остановленного ядра"
        );
        drop(occupied);
    }
    let mut first = start(&profile, None)?;
    ensure!(
        first.fresh_phrase.is_none() && first.note.is_none(),
        "неожиданное резервное подключение"
    );
    ensure!(
        first.at.link().word() == env::var("SEMA_DESK_LINK")?,
        "не тот транспорт первого процесса"
    );
    let client = Client::new(&first.at, first.token.clone());
    ensure!(client.health()?.ok, "сервер не готов");
    let Fetched::Changed(settings, _) = client.screen("settings", "", None)? else {
        anyhow::bail!("нет документа настроек")
    };
    ensure!(
        settings.active == "settings" && !settings.components.is_empty(),
        "получен другой экран"
    );
    ensure!(
        settings
            .components
            .iter()
            .any(|block| block.id == "settings-catalog"),
        "нет каталога"
    );
    let Fetched::Changed(found, _) = client.screen_query("settings", "", "пинатель", None)?
    else {
        anyhow::bail!("нет результатов поиска")
    };
    ensure!(
        found
            .components
            .iter()
            .flat_map(|group| &group.children)
            .flat_map(|row| &row.actions)
            .any(|a| a.action == "$goto" && a.target == "settings:watch"),
        "потерян переход из поиска к рабочим настройкам"
    );
    // В настоящем сервере первый запрос запускает сборку индекса в фоне.
    // Дожидаемся только явно обозначенного состояния прогрева.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let empty = loop {
        let Fetched::Changed(doc, _) =
            client.screen_query("settings", "", "несуществующееслово123456", None)?
        else {
            anyhow::bail!("нет пустого ответа")
        };
        if !doc.components.iter().any(|c| c.id == "index-building") {
            break doc;
        }
        ensure!(
            std::time::Instant::now() < until,
            "индекс настроек не собрался"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    ensure!(
        empty.components.iter().any(|c| c.style == "empty"),
        "не объяснён пустой поиск"
    );
    for (page,query) in [("settings:system",""),("settings","серверы"),("notifications",""),("settings:skills","")] {
        let Fetched::Changed(doc,_)=client.screen_query(page,"",query,None)? else{anyhow::bail!("нет раздела {page}")};
        let serialized=format!("{doc:?}");
        ensure!(!serialized.contains("settings:servers") && !serialized.contains("notifications@servers"),"лишняя навигация {page}");
        if page=="settings:skills" {ensure!(serialized.contains("Нет установленных скиллов"),"есть предустановки")}
    }
    check_draft(&client)?;
    // Личные задачи, Вики и память открываются без модели.
    for (screen, expected) in [("health", "health"), ("notifications", "notifications"),
        ("calendar", "calendar"), ("tasks:personal", "tasks:personal~wiki"),
        ("tasks:personal~wiki", "tasks:personal~wiki"), ("memory", "tasks:personal~wiki")] {
        let Fetched::Changed(d, _) = client.screen(screen, "", None)? else {
            anyhow::bail!("нет документа {screen}")
        };
        ensure!(d.active == expected, "открыт другой раздел вместо {screen}");
        if screen == "memory" {
            ensure!(d.active_panel=="memory" && d.filters.is_empty()
                && d.subtabs.iter().map(|tab| tab.id.as_str()).eq([
                    "memory", "memory:sessions", "memory:graph", "memory:log",
                ]),
                "доступ к областям должен быть в настройках памяти");
        }
        if screen == "calendar" {
            ensure!(d.tabs.iter().map(|t| t.id.as_str()).eq([
                "calendar:day", "calendar:work", "calendar:seven",
                "calendar:month", "calendar:year",
            ]), "неполное меню календаря");
            ensure!(d.components.iter().any(|c| c.style=="calendar-hours" && c.children.len()==7),
                "нет недельной сетки");
        }
    }
    for (screen, control) in [("settings:memory", "memory-auto"), ("settings:memory~guardrails", "newmask")] {
        let Fetched::Changed(doc, _) = client.screen(screen, "", None)? else {
            anyhow::bail!("нет настроек памяти")
        };
        ensure!(doc.active == "settings" && doc.active_panel == "settings:memory"
            && doc.active_subtab == screen && doc.components.iter().any(|c| {
                c.id == control || c.children.iter().any(|child| child.id == control)
            }),
            "нет формы {control} в {screen}");
    }
    let Fetched::Changed(task, _) = client.screen("tasks:personal~new", "", None)? else {
        anyhow::bail!("нет редактора задачи")
    };
    let add = task.components.iter().find_map(|c| c.submit.as_ref())
        .ok_or_else(||anyhow::anyhow!("нет команды добавления задачи"))?;
    client.action(&ActionRequest {
        action: add.action.clone(), target: add.target.clone(), screen: task.screen,
        params: [("title".into(),"Проверить встречу".into()),("status".into(),"working".into())].into(),
        ..Default::default()
    })?;
    let created = client.action(&ActionRequest {
        action: "new_chat".into(),
        screen: "chats".into(),
        ..Default::default()
    })?;
    let id = created
        .screen
        .strip_prefix("chat:")
        .ok_or_else(|| anyhow::anyhow!("чат не создан"))?;
    let title = "Проверка локального хранения";
    client.action(&ActionRequest {
        action: "rename_chat".into(),
        screen: created.screen.clone(),
        target: id.into(),
        params: [("value".into(), title.into())].into(),
        ..Default::default()
    })?;
    let Fetched::Changed(draft, _) = client.screen("calendar:new", "", None)? else {
        anyhow::bail!("нет формы календаря")
    };
    let form = draft
        .components
        .iter()
        .find(|c| c.id == "calendar-event")
        .ok_or_else(|| anyhow::anyhow!("нет формы события"))?;
    let submit = form
        .submit
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("нет формы сохранения события"))?;
    ensure!(
        submit.action == "calendar_save" && submit.target.ends_with(".0"),
        "ожидалось новое событие"
    );
    let note = "Личная заметка\nПроверить список перед встречей.";
    let mut params = std::collections::HashMap::new();
    for field in &form.fields {
        params.insert(field.name.clone(), field.value.clone());
    }
    ensure!(params.contains_key("notes"), "нет поля заметки");
    params.insert("notes".into(), note.into());
    params.insert("title".into(), "Планы на день".into());
    let event = client.action(&ActionRequest {
        action: submit.action.clone(),
        target: submit.target.clone(),
        screen: draft.screen.clone(),
        params,
        ..Default::default()
    })?;
    ensure!(
        event.screen.starts_with("calendar:event~"),
        "событие не сохранено"
    );
    let current_pid = std::fs::read_to_string(dir.join(PID_FILE))?;
    let duplicate = start(&profile, None);
    ensure!(
        duplicate.is_err(),
        "повторное открытие того же профиля запустило ещё одно ядро"
    );
    ensure!(
        std::fs::read_to_string(dir.join(PID_FILE))? == current_pid && client.health()?.ok,
        "второй запуск остановил активный профиль"
    );
    first.stop();
    ensure!(!dir.join(PID_FILE).exists(), "остался файл процесса");
    let mut second = start(&profile, None)?;
    ensure!(
        second.note.is_none() && second.token != first.token,
        "пропуск не обновлён или изменился транспорт"
    );
    ensure!(second.at.link() == first.at.link(), "сменился транспорт");
    let new_client = Client::new(&second.at, second.token.clone());
    let Fetched::Changed(tracker, _) = new_client.screen("tasks:personal~working", "", None)? else {
        anyhow::bail!("нет списка активных дел")
    };
    ensure!(tracker.components.iter().flat_map(|c| &c.children)
        .any(|c| c.subtitle == "Проверить встречу"), "не восстановлена задача в работе");
    let Fetched::Changed(saved, _) = new_client.screen(&created.screen, "", None)? else {
        anyhow::bail!("нет документа после запуска")
    };
    ensure!(
        saved.screen == created.screen
            && (saved.heading == title
                || saved.title == title
                || saved.panel.iter().any(|item| item.title == title)),
        "не восстановлено имя локального чата"
    );
    let Fetched::Changed(reopened, _) = new_client.screen(&event.screen, "", None)? else {
        anyhow::bail!("событие не открылось")
    };
    ensure!(
        reopened
            .components
            .iter()
            .flat_map(|c| &c.fields)
            .any(|field| field.name == "notes" && field.value == note),
        "потерян текст заметки"
    );
    let old = Client::new(&second.at, first.token.clone());
    let Err(refusal) = old.screen("settings", "", None) else {
        anyhow::bail!("истёкший пропуск принят")
    };
    ensure!(
        refusal.to_string().contains("HTTP 401") || refusal.to_string().contains("HTTP 403"),
        "не подтверждён отказ по старому пропуску: {refusal}"
    );
    second.stop();
    ensure!(!dir.join(PID_FILE).exists(), "остался второй процесс");
    Ok(())
}

fn check_draft(client: &Client) -> Result<()> {
    let screen = "settings:watch~chats";
    let read = || -> Result<crate::dsl::Field> {
        let Fetched::Changed(doc, _) = client.screen(screen, "", None)? else {
            anyhow::bail!("нет формы")
        };
        doc.components
            .into_iter()
            .flat_map(|c| c.fields)
            .find(|f| f.name == "nudge_max" && !f.revision.is_empty())
            .ok_or_else(|| anyhow::anyhow!("нет версии"))
    };
    let f = read()?;
    let request = |v: &str| {
        let mut r = ActionRequest {
            action: "set_chat_settings".into(),
            screen: screen.into(),
            ..Default::default()
        };
        crate::draft::collect(&f, v.into(), &mut r.params);
        r
    };
    let Fetched::Changed(original, tag) = client.screen(screen, "", None)? else {
        anyhow::bail!("нет исходного документа")
    };
    let mut other = request("7");
    let neighbour = original
        .components
        .iter()
        .flat_map(|c| &c.fields)
        .find(|f| f.name == "nudge_after")
        .ok_or_else(|| anyhow::anyhow!("нет соседнего поля"))?;
    crate::draft::collect(neighbour, "19".into(), &mut other.params);
    client.action(&other)?;
    let Fetched::Changed(mut current, _) = client.screen(screen, "", tag.as_deref())? else {
        anyhow::bail!("изменение не замечено при повторном входе")
    };
    let (reset, note) =
        crate::draft::sync(
            &original.components,
            &mut current.components,
            |key| match key {
                "work-chats/nudge_max" => Some("9".into()),
                "work-chats/nudge_after" => Some(neighbour.value.clone()),
                _ => None,
            },
        );
    ensure!(note.as_deref().is_some_and(|s| s.contains('7')));
    ensure!(reset == ["work-chats/nudge_after"]);
    let mut stale = request("9");
    for expected in ["7", "8"] {
        let e = client
            .action(&stale)
            .err()
            .ok_or_else(|| anyhow::anyhow!("пропущен конфликт"))?;
        let (msg, next) = e
            .downcast_ref::<crate::draft::Conflict>()
            .and_then(|c| c.retry(&stale.params))
            .ok_or_else(|| anyhow::anyhow!("повтор не подготовлен {e}"))?;
        ensure!(
            msg.contains(&format!("На сервере {expected}, у вас 9")) && read()?.value == expected
        );
        stale.params = next;
        if expected == "7" {
            let mut fresh = request("8");
            fresh
                .params
                .insert("_rev.nudge_max".into(), read()?.revision);
            client.action(&fresh)?;
        }
    }
    client.action(&stale)?;
    ensure!(read()?.value == "9");
    Ok(())
}
