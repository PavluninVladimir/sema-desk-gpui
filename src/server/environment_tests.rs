use super::{command, new_token};
use anyhow::Result;
use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
use std::path::Path;
use std::{env, fs, process::Command};

const PROBE: &str = "DESK_TEST_SERVER_ENV";
const SHARED: &[(&str, &str)] = &[
    ("LOGNAME", "desk-test"),
    ("USERPROFILE", "/test/userprofile"),
    ("APPDATA", "/test/appdata"),
    ("LOCALAPPDATA", "/test/localappdata"),
    ("XDG_CONFIG_HOME", "/test/config"),
    ("HTTP_PROXY", "http://proxy.test:3128"),
    ("HTTPS_PROXY", "http://proxy.test:3129"),
    ("NO_PROXY", "example.test"),
    ("ALL_PROXY", "socks5://proxy.test:1080"),
    ("http_proxy", "http://lower-proxy.test:3128"),
    ("https_proxy", "http://lower-proxy.test:3129"),
    ("no_proxy", "lower.example.test"),
    ("all_proxy", "socks5://lower-proxy.test:1080"),
    ("SSL_CERT_FILE", "/test/ca.pem"),
    ("SSL_CERT_DIR", "/test/certs"),
];

#[test]
fn forwards_user_environment_and_isolates_spaces() -> Result<()> {
    if let Some(dir) = env::var_os(PROBE) {
        return check_server_environment(Path::new(&dir));
    }

    let dir = env::temp_dir().join(format!("desk-env-{}", new_token()?));
    fs::create_dir(&dir)?;
    // Подставляем контрольные переменные в отдельном процессе, чтобы не менять
    // окружение других тестов. HOME и USER берём у родительского процесса.
    let mut probe = Command::new(env::current_exe()?);
    probe
        .env_clear()
        .args([
            "--exact",
            "server::environment_tests::forwards_user_environment_and_isolates_spaces",
        ])
        .env(PROBE, &dir)
        .envs(SHARED.iter().copied())
        .env("SEMA_DATA", dir.join("foreign-space"))
        .env("TMPDIR", dir.join("foreign-tmp"))
        .env("TEMP", dir.join("foreign-tmp"))
        .env("TMP", dir.join("foreign-tmp"))
        .env("SEMA_HOST_ALIAS", "foreign.test")
        .env("SEMA_PHONE_SOCKET", dir.join("foreign.sock"))
        .env("OPENAI_API_KEY", "не ключ, а контрольная строка");
    for name in ["HOME", "USER"] {
        if let Some(value) = env::var_os(name) {
            probe.env(name, value);
        }
    }
    let status = probe.status();
    fs::remove_dir_all(dir)?;
    assert!(status?.success());
    Ok(())
}

fn check_server_environment(dir: &Path) -> Result<()> {
    let script_path = dir.join("server-probe");
    let shared = ["HOME", "USER"]
        .into_iter()
        .chain(SHARED.iter().map(|(name, _)| *name));
    let names = shared
        .chain(["SEMA_DATA", "TMPDIR", "TEMP", "TMP"])
        .collect::<Vec<_>>();
    let mut script = String::from(
        "#!/bin/sh\nset -eu\n\
         test -z \"${SEMA_HOST_ALIAS+x}${SEMA_PHONE_SOCKET+x}${OPENAI_API_KEY+x}\"\n",
    );
    for name in &names {
        script.push_str(&format!("printf '%s\\000' \"${{{name}-}}\"\n"));
    }
    fs::write(&script_path, script)?;
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;

    for id in ["local", "other"] {
        let data = dir.join(id);
        let tmp = data.join("tmp");
        let output = command(&script_path, &data, "тестовый ключ")?.output()?;
        assert!(
            output.status.success(),
            "В дочерний процесс попали чужие переменные"
        );
        let values = output.stdout.split(|&byte| byte == 0);
        for (name, value) in names.iter().zip(values) {
            let expected = match *name {
                "SEMA_DATA" => data.as_os_str().to_owned(),
                "TMPDIR" | "TEMP" | "TMP" => tmp.as_os_str().to_owned(),
                name => env::var_os(name).unwrap_or_default(),
            };
            assert!(value == expected.as_bytes(), "Неверное значение {name}");
        }
        assert_eq!(
            output.stdout.iter().filter(|&&byte| byte == 0).count(),
            names.len()
        );
        assert!(tmp.is_dir());
    }
    Ok(())
}
