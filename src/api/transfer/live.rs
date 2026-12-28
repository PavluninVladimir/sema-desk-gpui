//! Сквозная проверка API Desk с двумя отдельными процессами Сёмы.
use super::{Connection, DST, SRC, request};
use crate::{api::Client, link::Endpoint};
use anyhow::{Context, Result, anyhow, ensure};
use serde_json::json;
use std::{
    env, fs,
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Result<Self> {
        let parent = env::temp_dir().canonicalize()?;
        let path = parent.join(format!("sema-transfer-{}", nonce()?));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn nonce() -> Result<String> {
    let mut raw = [0; 24];
    getrandom::fill(&mut raw).map_err(|e| anyhow!("Нет случайных чисел: {e}"))?;
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}

struct TestTls {
    ca: PathBuf,
    cert: PathBuf,
    key: PathBuf,
    port: u16,
}

impl TestTls {
    fn new(root: &Path) -> Result<Self> {
        fs::write(
            root.join("tls.conf"),
            "[req]\nprompt=no\ndistinguished_name=name\n[name]\nCN=Sema Transfer Fixture\n\
             [ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n\
             [server]\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n",
        )?;
        for args in [
            "req -new -newkey rsa:2048 -nodes -x509 -days 1 -config tls.conf -extensions ca -keyout ca.key -out ca.pem",
            "req -new -newkey rsa:2048 -nodes -config tls.conf -keyout tls.key -out tls.csr",
            "x509 -req -in tls.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 1 -extfile tls.conf -extensions server -out tls.pem",
        ] {
            let status = Command::new("openssl")
                .args(args.split_whitespace())
                .current_dir(root)
                .env_clear()
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .context("Не удалось запустить openssl для тестовых сертификатов")?;
            ensure!(status.success(), "Не удалось создать тестовый сертификат");
        }
        Ok(Self {
            ca: root.join("ca.pem"),
            cert: root.join("tls.pem"),
            key: root.join("tls.key"),
            port: free_port()?,
        })
    }

    fn address(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }

    fn root_pem(&self) -> String {
        self.ca.to_string_lossy().into_owned()
    }
}

fn free_port() -> Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

struct TestCore {
    bin: PathBuf,
    dir: PathBuf,
    port: u16,
    key: String,
    desk: String,
    owner: String,
    child: Option<Child>,
}

impl TestCore {
    fn create(bin: &Path, dir: PathBuf, exclude: &[u16]) -> Result<Self> {
        fs::create_dir(&dir)?;
        let port = loop {
            let port = free_port()?;
            if !exclude.contains(&port) {
                break port;
            }
        };
        let mut core = Self {
            bin: bin.to_owned(),
            dir,
            port,
            key: nonce()?,
            desk: format!("sema_d_{}", nonce()?),
            owner: String::new(),
            child: None,
        };
        let path = core.dir.join("owner.key");
        let status = core.command().arg("-workspace-owner").arg(&path).status()?;
        ensure!(status.success(), "Тестовое ядро не выдало владельца");
        core.owner = fs::read_to_string(path)?.trim().to_owned();
        ensure!(!core.owner.is_empty(), "Пустой тестовый пропуск");
        Ok(core)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.bin);
        cmd.current_dir(&self.dir)
            .env_clear()
            .env("SEMA_KEY", &self.key)
            .env("SEMA_DESK_TOKEN", &self.desk)
            .arg("-data")
            .arg(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    }

    fn start(&mut self, tls: Option<&TestTls>) -> Result<()> {
        let mut cmd = self.command();
        cmd.arg("-listen").arg(format!("127.0.0.1:{}", self.port));
        if let Some(tls) = tls {
            cmd.env("SEMA_TLS_CERT", &tls.cert)
                .env("SEMA_TLS_KEY", &tls.key)
                .env("SEMA_TLS_LISTEN", format!("127.0.0.1:{}", tls.port));
        }
        self.child = Some(cmd.spawn()?);
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            ensure!(
                self.child.as_mut().unwrap().try_wait()?.is_none(),
                "Тестовое ядро завершилось при запуске"
            );
            let tls_up = tls.is_none_or(|t| TcpStream::connect(("127.0.0.1", t.port)).is_ok());
            if tls_up && self.client().health().is_ok_and(|health| health.ok) {
                return Ok(());
            }
            ensure!(Instant::now() < until, "Тестовое ядро не поднялось");
            thread::sleep(Duration::from_millis(30));
        }
    }

    fn client(&self) -> Client {
        Client::new(&Endpoint::Port(self.port), self.desk.clone())
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn sql(&self, query: &str) -> Result<String> {
        let out = Command::new("sqlite3")
            .arg("-batch")
            .arg("-bail")
            .arg("-cmd")
            .arg(".timeout 3000")
            .arg(self.dir.join("sema.db"))
            .arg(query)
            .output()
            .context("Нужен sqlite3 для изолированных фикстур")?;
        ensure!(out.status.success(), "Операция с тестовой SQLite не прошла");
        Ok(String::from_utf8(out.stdout)?.trim().to_owned())
    }
}

impl Drop for TestCore {
    fn drop(&mut self) {
        self.stop();
    }
}

fn seed(source: &TestCore, target: &TestCore) -> Result<()> {
    source.sql(
        r#"BEGIN;
         INSERT INTO personal_tasks(id,title,due) VALUES('fixture-task','Transfer fixture task','2026-12-27');
         INSERT INTO wiki_pages(id,title,body,updated) VALUES('fixture-note','Transfer fixture note','Illustrative note',1);
         INSERT INTO calendar_events(id,calendar,remote_id,revision,date_only,start_at,end_at,content)
         VALUES('fixture-meeting','local','',1,1,'2026-12-27','2026-12-28',
           '{"ID":"fixture-meeting","Calendar":"local","Title":"Transfer fixture meeting","AllDay":true,"StartDate":"2026-12-27","EndDate":"2026-12-28","Notes":"Excluded meeting note"}');
         COMMIT;"#,
    )?;
    target.sql(
        "INSERT INTO personal_tasks(id,title) VALUES('target-task','Independent target task');",
    )?;
    Ok(())
}

fn counts(core: &TestCore) -> Result<String> {
    core.sql(
        "SELECT (SELECT count(*) FROM personal_tasks),(SELECT count(*) FROM calendar_events),(SELECT count(*) FROM wiki_pages);",
    )
}

fn all_sections() -> Vec<String> {
    ["tasks", "calendar", "notes"]
        .into_iter()
        .map(String::from)
        .collect()
}

#[test]
#[ignore = "нужен сборочный SEMA_TRANSFER_TEST_SERVER, openssl и sqlite3; только временные ядра"]
fn transfer_across_temporary_cores() -> Result<()> {
    let bin = PathBuf::from(
        env::var_os("SEMA_TRANSFER_TEST_SERVER")
            .context("Укажите сборочный SEMA_TRANSFER_TEST_SERVER")?,
    );
    ensure!(
        bin.is_absolute() && bin.is_file(),
        "Нужен абсолютный путь к сборке Сёмы"
    );
    let root = TestDir::new()?;
    let tls = TestTls::new(&root.0)?;
    let mut source = TestCore::create(&bin, root.0.join("source"), &[tls.port])?;
    let mut target = TestCore::create(&bin, root.0.join("target"), &[tls.port, source.port])?;
    seed(&source, &target)?;
    source.start(None)?;
    target.start(Some(&tls))?;

    ensure!(
        Connection::connect(
            source.client(),
            tls.address(),
            target.owner.clone(),
            String::new()
        )
        .is_err(),
        "Принят сертификат от неизвестного центра"
    );
    ensure!(
        Connection::connect(
            Client::new(&Endpoint::Port(source.port), "invalid-desk-prop"),
            tls.address(),
            target.owner.clone(),
            tls.root_pem(),
        )
        .is_err(),
        "Локальный источник доступен без пропуска Desk"
    );
    let connect = |source: &TestCore, target: &TestCore| {
        Connection::connect(
            source.client(),
            tls.address(),
            target.owner.clone(),
            tls.root_pem(),
        )
    };
    let live = connect(&source, &target)?;
    ensure!(
        live.origin() == tls.address(),
        "Неправильный адрес назначения"
    );
    ensure!(
        connect(&target, &target).is_err(),
        "Перенос принят внутри одного пространства"
    );
    let issued = request(
        &live.target,
        "POST",
        &format!("{DST}/{}/members", live.destination),
        json!({"account":"fixture-member","role":"member","rules":[]}),
    )?;
    let member = issued["token"]
        .as_str()
        .context("Нет тестового пропуска участника")?;
    ensure!(
        Connection::connect(
            source.client(),
            tls.address(),
            member.to_owned(),
            tls.root_pem()
        )
        .is_err(),
        "Пропуск участника принят вместо пропуска владельца"
    );
    ensure!(counts(&target)? == "1|0|0", "Привязка скопировала данные");
    let plan = live.prepare(all_sections())?;
    ensure!(
        live.receipt(&plan.id).is_err(),
        "Выдана квитанция для плана без подтверждения"
    );
    ensure!(
        plan.sections.len() == 3
            && plan
                .sections
                .iter()
                .all(|section| section.available && section.count == 1)
            && counts(&target)? == "1|0|0",
        "Опись или исходное состояние не совпали"
    );
    let direct = request(
        &live.source,
        "POST",
        &format!("{SRC}/plans/{}/export", plan.id),
        json!({"revision":plan.revision}),
    );
    ensure!(direct.is_err(), "Содержимое выдано без подтверждения");

    source.stop();
    ensure!(
        live.confirm(&plan).is_err() && counts(&target)? == "1|0|0",
        "При обрыве источника получатель сохранил неполный пакет"
    );
    source.start(None)?;
    let after_interrupt = connect(&source, &target)?;
    let receipt = after_interrupt.confirm(&plan)?;
    ensure!(
        receipt.inserted.total() == 3,
        "После обрыва не вернулась квитанция"
    );
    // У процесса может потеряться ответ на приём. Новый клиент читает
    // квитанцию той же операции без изменения локального состояния.
    let latest = connect(&source, &target)?;
    let retry = latest.confirm(&plan)?;
    ensure!(
        retry.state == "applied" && retry.inserted.total() == 3 && counts(&target)? == "2|1|1",
        "Повтор создал дубли"
    );
    ensure!(
        target
            .sql("SELECT json_extract(content,'$.Notes') FROM calendar_events;")?
            .is_empty(),
        "Скопированы исключённые заметки события"
    );

    let number = receipt.id.clone();
    drop((live, after_interrupt, latest, plan, receipt, retry));
    target.stop();
    target.start(Some(&tls))?;
    let latest = connect(&source, &target)?;
    let found = latest.receipt(&format!(" {} ", number.to_ascii_uppercase()))?;
    ensure!(
        found.id == number
            && found.state == "applied"
            && found.inserted.total() == 3
            && counts(&target)? == "2|1|1",
        "Повторное подключение по номеру не восстановило квитанцию"
    );
    let mut member_client = latest.target.clone();
    member_client.token = member.to_owned();
    let operation = format!("{}/{}", latest.path(), number);
    ensure!(
        request(&member_client, "GET", &operation, serde_json::Value::Null).is_err()
            && request(
                &member_client,
                "POST",
                &format!("{operation}/rollback"),
                json!({"confirmed":true})
            )
            .is_err(),
        "Участник получил квитанцию или доступ к откату по известному номеру"
    );

    let duplicate = latest.prepare(all_sections())?;
    let result = latest.confirm(&duplicate)?;
    ensure!(
        result.duplicates.total() == 3 && result.inserted.total() == 0,
        "Новый план создал дубли"
    );
    latest.rollback(&result)?;
    ensure!(
        counts(&target)? == "2|1|1",
        "Откат дублей затронул оригинальный перенос"
    );
    let undone = latest.rollback(&found)?;
    ensure!(
        undone.state == "rolled_back" && counts(&target)? == "1|0|0" && counts(&source)? == "1|1|1",
        "Откат затронул посторонние записи"
    );
    ensure!(
        latest.receipt(&number)?.state == "rolled_back",
        "Откат не отражён в квитанции"
    );

    let cancelled = latest.prepare(vec!["tasks".into()])?;
    latest.cancel(&cancelled)?;
    ensure!(
        latest.confirm(&cancelled).is_err() && counts(&target)? == "1|0|0",
        "Отзыв плана не остановил перенос"
    );
    let protected = latest.prepare(vec!["tasks".into()])?;
    for mode in ["local", "hybrid"] {
        source.sql(&format!(
            "INSERT INTO settings(key,value) VALUES('profile.mode','{mode}') ON CONFLICT(key) DO UPDATE SET value=excluded.value;"
        ))?;
        ensure!(
            connect(&source, &target).is_err()
                && latest.confirm(&protected).is_err()
                && counts(&target)? == "1|0|0",
            "Защищённый режим открыл передачу"
        );
    }
    source.sql("UPDATE settings SET value='normal' WHERE key='profile.mode';")?;
    latest.cancel(&protected)?;
    let protected_target = latest.prepare(vec!["tasks".into()])?;
    target.sql("INSERT INTO settings(key,value) VALUES('profile.mode','local');")?;
    ensure!(
        latest.confirm(&protected_target).is_err() && counts(&target)? == "1|0|0",
        "Защищённый профиль получателя принял подготовленный перенос"
    );
    target.sql("UPDATE settings SET value='normal' WHERE key='profile.mode';")?;
    latest.cancel(&protected_target)?;

    let edited = latest.prepare(vec!["tasks".into()])?;
    let edited_receipt = latest.confirm(&edited)?;
    target.sql("UPDATE personal_tasks SET title='Independent target change',version=version+1 WHERE id<>'target-task';")?;
    ensure!(
        latest.rollback(&edited_receipt).is_err() && counts(&target)? == "2|0|0",
        "Откат удалил изменённую запись"
    );
    let revoked = latest.prepare(vec!["tasks".into()])?;
    target.sql("UPDATE api_tokens SET revoked='2026-12-27T00:00:00Z' WHERE scopes='workspace';")?;
    ensure!(
        latest.confirm(&revoked).is_err()
            && latest.receipt(&edited_receipt.id).is_err()
            && latest.rollback(&edited_receipt).is_err()
            && counts(&target)? == "2|0|0",
        "Отозванный пропуск изменил данные"
    );
    Ok(())
}
