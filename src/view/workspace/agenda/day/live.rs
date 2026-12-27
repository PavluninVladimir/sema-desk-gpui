//! Проверка Desk с двумя новыми ядрами, тестовым хранилищем ключей и временным корнем.
use super::{Day, Interval};
use crate::{
    api::{ActionRequest, Client, Fetched, Visibility},
    server::start,
    spaces::{Color, Home},
};
use anyhow::{Context, Result, ensure};
use jiff::{civil::Date, tz::TimeZone};
use std::{env, path::Path};

#[test]
#[ignore = "нужны SEMA_DESK_SERVER, новый временный SEMA_DESK_ROOT и SEMA_DESK_TEST_KEYS=1"]
fn agenda_across_temporary_cores() -> Result<()> {
    ensure!(
        env::var_os("SEMA_DESK_SERVER").is_some()
            && env::var_os("SEMA_DESK_ROOT").is_some()
            && env::var("SEMA_DESK_TEST_KEYS").as_deref() == Ok("1"),
        "Задайте сервер, временный корень и тестовое хранилище"
    );
    let home = Home::locate()?;
    let parent = home
        .root()
        .parent()
        .context("Нужен временный родительский каталог")?
        .canonicalize()?;
    ensure!(
        !home.single()
            && !home.root().exists()
            && (parent.starts_with(env::temp_dir().canonicalize()?)
                || parent.starts_with(Path::new("/tmp").canonicalize()?)),
        "Нужен новый временный корень"
    );
    let local_list = home.open()?;
    let local = home.profile(&local_list.current);
    let work_list = home.create("Команда", Color::Blue)?;
    let work = home.profile(&work_list.current);
    let local_space = local_list
        .spaces
        .into_iter()
        .find(|space| space.id == local.id)
        .unwrap();
    let work_space = work_list
        .spaces
        .into_iter()
        .find(|space| space.id == work.id)
        .unwrap();
    let first = start(&local, None)?;
    let mut second = start(&work, None)?;
    let first_client = Client::new(&first.at, first.token.clone());
    let second_client = Client::new(&second.at, second.token.clone());
    let unauthorized = Client::new(&first.at, "sema_d_test_invalid");
    let date: Date = "2026-12-27".parse()?;
    let zone = "Europe/Samara";
    let bounds = Interval::day(date, &TimeZone::get(zone)?);
    ensure!(
        unauthorized.agenda_day(date, zone).is_err(),
        "Запрос без пропуска принят"
    );

    add_event(&first_client, date, "Личная встреча")?;
    add_event(&second_client, date, "Закрытая тема команды")?;
    let initial = first_client.agenda_day(date, zone)?;
    ensure!(
        initial.partial && initial.items.is_empty(),
        "Видимость по умолчанию открыта"
    );
    let mut details = initial.settings.clone();
    details.visibility = Visibility::Details;
    first_client.save_agenda(&details, &initial.revision)?;
    let saved = first_client.agenda_day(date, zone)?;
    ensure!(
        saved.settings == details && saved.revision != initial.revision,
        "Сервер не подтвердил новые настройки"
    );
    let stale = first_client.save_agenda(&initial.settings, &initial.revision);
    ensure!(
        stale.is_err_and(|e| e.to_string().contains("Настройки изменились")),
        "Устаревшая версия не отклонена"
    );

    let work_initial = second_client.agenda_day(date, zone)?;
    ensure!(
        work_initial.settings.visibility == Visibility::Hidden,
        "Правка дошла до другого пространства"
    );
    let mut busy = work_initial.settings;
    busy.visibility = Visibility::Busy;
    second_client.save_agenda(&busy, &work_initial.revision)?;
    let collect = || {
        Day::collect(
            bounds,
            vec![
                (
                    local_space.clone(),
                    first_client.agenda_day(date, zone).ok(),
                ),
                (
                    work_space.clone(),
                    second_client.agenda_day(date, zone).ok(),
                ),
            ],
        )
    };
    let complete = collect();
    ensure!(
        complete.free.as_ref().is_some_and(|free| free.len() == 2)
            && complete.rows.len() == 2
            && complete
                .rows
                .iter()
                .any(|row| row.title == "Личная встреча")
            && complete.rows.iter().any(|row| row.title == "Занято"),
        "Получена неожиданная повестка двух пространств"
    );

    let work_current = second_client.agenda_day(date, zone)?;
    let mut revoke = work_current.settings;
    revoke.visibility = Visibility::Hidden;
    second_client.save_agenda(&revoke, &work_current.revision)?;
    let revoked = collect();
    ensure!(
        revoked
            .coverage_warning()
            .is_some_and(|warning| warning.contains("Команда"))
            && revoked.free.is_none()
            && revoked.rows.len() == 1
            && revoked.rows[0].title == "Личная встреча",
        "Отзыв видимости не убрал данные и вывод об общей доступности"
    );
    let hidden = second_client.agenda_day(date, zone)?;
    second_client.save_agenda(&busy, &hidden.revision)?;
    ensure!(collect().rows.len() == 2, "Занятость не вернулась");
    second.stop();
    let offline = collect();
    ensure!(
        second_client.agenda_day(date, zone).is_err()
            && offline
                .coverage_warning()
                .is_some_and(|warning| warning.contains("Команда"))
            && offline.free.is_none()
            && offline.rows.len() == 1
            && offline.rows[0].title == "Личная встреча",
        "После потери связи видны данные из прежнего снимка или показана общая доступность"
    );
    Ok(())
}

fn add_event(client: &Client, date: Date, title: &str) -> Result<()> {
    let Fetched::Changed(draft, _) = client.screen("calendar:new", "", None)? else {
        anyhow::bail!("Нет формы календаря");
    };
    let form = draft
        .components
        .iter()
        .find(|part| part.id == "calendar-event")
        .context("Нет полей события")?;
    let submit = form
        .submit
        .as_ref()
        .context("Нет команды сохранения события")?;
    let mut params: std::collections::HashMap<_, _> = form
        .fields
        .iter()
        .map(|field| (field.name.clone(), field.value.clone()))
        .collect();
    for (name, value) in [
        ("title", title.to_owned()),
        ("start_date", date.to_string()),
        ("end_date", date.to_string()),
        ("start_time", "10:00".into()),
        ("end_time", "11:00".into()),
        ("all_day", "false".into()),
    ] {
        params.insert(name.into(), value);
    }
    let saved = client.action(&ActionRequest {
        action: submit.action.clone(),
        target: submit.target.clone(),
        screen: draft.screen,
        params,
        ..Default::default()
    })?;
    ensure!(
        saved.screen.starts_with("calendar:event~"),
        "Событие не сохранилось"
    );
    Ok(())
}
