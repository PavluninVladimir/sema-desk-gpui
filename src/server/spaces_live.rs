//! Проверка с настоящим Сёмой. Нужен новый временный корень и sqlite3.
use super::{PID_FILE, start};
use crate::{
    api::{ActionRequest, Client, Fetched},
    spaces::{Color, Home, Profile},
};
use anyhow::{Context, Result, ensure};
use std::{env, fs, path::Path, process::Command};

const A: &str = "BerylliumSpaceAlphaDeskNine";
const B: &str = "VanadiumSpaceBetaDeskNine";

#[test]
#[ignore = "нужны SEMA_DESK_SERVER, новый SEMA_DESK_ROOT и SEMA_DESK_TEST_KEYS=1"]
fn isolated_memory() -> Result<()> {
    ensure!(
        env::var_os("SEMA_DESK_SERVER").is_some()
            && env::var_os("SEMA_DESK_ROOT").is_some()
            && env::var("SEMA_DESK_TEST_KEYS").as_deref() == Ok("1"),
        "Задайте сервер, временный корень и тестовое хранилище"
    );
    let home = Home::locate()?;
    ensure!(
        !home.single() && !home.root().exists(),
        "Нужен новый временный корень"
    );
    ensure!(
        home.root()
            .parent()
            .context("Нужен временный родительский каталог")?
            .canonicalize()?
            .starts_with(env::temp_dir().canonicalize()?)
            || home
                .root()
                .parent()
                .unwrap()
                .canonicalize()?
                .starts_with(Path::new("/tmp").canonicalize()?),
        "Корень должен находиться во временном каталоге"
    );
    let local = home.profile(&home.open()?.current);
    let work = home.profile(&home.create("Работа", Color::Blue)?.current);
    let recovery = {
        let mut first = start(&local, None)?;
        let second = start(&work, None)?;
        check_empty(&Client::new(&first.at, first.token.clone()))?;
        check_empty(&Client::new(&second.at, second.token.clone()))?;
        first
            .fresh_phrase
            .take()
            .context("Нет фразы нового основного пространства")?
    };
    let a = seed(&local, A)?;
    let b = seed(&work, B)?;
    for round in 0..2 {
        let first = start(&local, None)?;
        let second = start(&work, None)?;
        let client_a = Client::new(&first.at, first.token.clone());
        let client_b = Client::new(&second.at, second.token.clone());
        if round == 0 {
            for (client, value) in [(&client_a, "75"), (&client_b, "90")] {
                client.action(&ActionRequest {
                    screen: "settings:memory".into(),
                    action: "save_memory_auto".into(),
                    params: [("auto_above".into(), value.into())].into(),
                    ..Default::default()
                })?;
            }
        }
        let pid_a = fs::read(local.data.join(PID_FILE))?;
        let pid_b = fs::read(work.data.join(PID_FILE))?;
        ensure!(pid_a != pid_b, "Пространства получили один процесс");
        for (profile, client, id, own, other) in [
            (&local, &client_a, a, A, B),
            (&work, &client_b, b, B, A),
            (&local, &client_a, a, A, B),
        ] {
            home.select(&profile.id)?;
            let Fetched::Changed(settings, _) = client.screen("settings:memory", "", None)? else {
                anyhow::bail!("Нет настроек памяти")
            };
            let threshold = settings.components.iter().flat_map(|c| &c.children)
                .find(|c| c.id == "memory-auto")
                .and_then(|form| form.fields.iter().find(|f| f.name == "auto_above"))
                .context("Нет порога разбора памяти")?;
            ensure!(
                threshold.value == if profile.id == local.id { "75" } else { "90" },
                "Порог разбора памяти не сохранился в своём пространстве"
            );
            check_marker(client, "memory", id, own, other)?;
            check_marker(client, &format!("memory:rec:{id}"), id, own, other)?;
            check_index(profile, id, own, other)?;
            check_files(&profile.data, other)?;
        }
        ensure!(
            fs::read(local.data.join(PID_FILE))? == pid_a
                && fs::read(work.data.join(PID_FILE))? == pid_b,
            "Переключение изменило PID пространства"
        );
        ensure!(
            start(&local, None).is_err() && client_a.health()?.ok,
            "Замок не защищает действующий профиль"
        );
        drop((first, second));
        ensure!(
            !local.data.join(PID_FILE).exists() && !work.data.join(PID_FILE).exists(),
            "Остались файлы процессов"
        );
        check_files(&local.data, B)?;
        check_files(&work.data, A)?;
    }
    let empty = home.profile(&home.create("Новое", Color::Cherry)?.current);
    let third = start(&empty, None)?;
    check_empty(&Client::new(&third.at, third.token.clone()))?;
    ensure!(
        sql(&empty, "SELECT count(*) FROM memories;")? == "0",
        "Память нового пространства заполнена"
    );
    check_files(&empty.data, A)?;
    check_files(&empty.data, B)?;
    let test_key = home.root().join(".test-keys").join(&local.id);
    fs::rename(&test_key, test_key.with_extension("test-backup"))?;
    ensure!(
        start(&local, None)
            .err()
            .is_some_and(|e| e.is::<crate::keystore::MissingKey>()),
        "Прежняя база открылась без ключа"
    );
    let wrong = crate::phrase::new_phrase()?;
    ensure!(
        start(&local, Some(&wrong))
            .err()
            .is_some_and(|e| e.is::<super::RecoveryError>()),
        "Принята неправильная фраза восстановления"
    );
    let restored = start(&local, Some(&recovery))?;
    ensure!(
        restored.fresh_phrase.is_none(),
        "Сёма повторно предлагает записать фразу"
    );
    check_marker(
        &Client::new(&restored.at, restored.token.clone()),
        "memory",
        a,
        A,
        B,
    )?;
    Ok(())
}

fn sql(profile: &Profile, query: &str) -> Result<String> {
    let output = Command::new("sqlite3")
        .arg(profile.data.join("sema.db"))
        .arg(query)
        .output()?;
    ensure!(
        output.status.success(),
        "sqlite3: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn seed(profile: &Profile, marker: &str) -> Result<i64> {
    // В экране памяти нет действия для создания факта без модели.
    let statement = format!(
        "BEGIN; INSERT INTO memories (kind, area, text, agent, created, confirmed) \
        VALUES ('fact', 'desk-test', '{marker}', 'Desk test', CURRENT_TIMESTAMP, 1); \
        INSERT INTO memories_fts (rowid,text) VALUES (last_insert_rowid(), '{marker}'); COMMIT; \
        SELECT id FROM memories WHERE text = '{marker}';"
    );
    Ok(sql(profile, &statement)?.parse()?)
}

fn check_marker(client: &Client, screen: &str, id: i64, own: &str, other: &str) -> Result<()> {
    let Fetched::Changed(doc, _) = client.screen(screen, "", None)? else {
        anyhow::bail!("Нет документа памяти")
    };
    let text = format!("{doc:?}");
    ensure!(
        text.contains(own) && !text.contains(other),
        "На экране {screen} не совпало содержимое записи {id}"
    );
    Ok(())
}

fn check_index(profile: &Profile, id: i64, own: &str, other: &str) -> Result<()> {
    let own_found = sql(
        profile,
        &format!("SELECT rowid FROM memories_fts WHERE memories_fts MATCH '{own}';"),
    )?;
    let other_found = sql(
        profile,
        &format!("SELECT rowid FROM memories_fts WHERE memories_fts MATCH '{other}';"),
    )?;
    ensure!(
        own_found == id.to_string() && other_found.is_empty(),
        "Поисковый индекс смешал пространства"
    );
    Ok(())
}

fn check_empty(client: &Client) -> Result<()> {
    let Fetched::Changed(doc, _) = client.screen("memory", "", None)? else {
        anyhow::bail!("Нет документа памяти")
    };
    let text = format!("{doc:?}");
    ensure!(
        text.contains("Записей пока нет") && !text.contains(A) && !text.contains(B),
        "Память нового пространства не пуста"
    );
    Ok(())
}

fn check_files(dir: &Path, other: &str) -> Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let kind = item.file_type()?;
        let path = item.path();
        ensure!(
            !kind.is_symlink(),
            "В пространстве найдена символическая ссылка"
        );
        if kind.is_dir() {
            check_files(&path, other)?;
        }
        if kind.is_file() {
            ensure!(
                !fs::read(&path)?
                    .windows(other.len())
                    .any(|bytes| bytes == other.as_bytes()),
                "Метка другого пространства найдена в {}",
                path.display()
            );
        }
    }
    Ok(())
}
