use super::*;
use anyhow::bail;

fn test_home() -> Result<Home> {
    let root = Path::new("/tmp").join(format!("sd-space-{}", random_id()?));
    Ok(Home {
        root,
        single: None,
        test_keys: true,
    })
}

#[test]
fn legacy_profile_preserves_its_data_and_key() -> Result<()> {
    let home = test_home()?;
    let local = home.profile(LOCAL);
    private_dir(&local.data)?;
    let key = crate::keystore::prepare(&local, false)?;
    crate::keystore::confirm(&local)?;
    fs::write(local.data.join("sema.db"), "Прежние данные".as_bytes())?;
    let list = home.open()?;
    assert_eq!(list.current, LOCAL);
    assert_eq!(list.spaces[0].name, "Основное");
    assert_eq!(local.data, home.root.join("local"));
    assert!(crate::keystore::prepare(&local, false)?.value == key.value);
    assert_eq!(
        fs::read_to_string(local.data.join("sema.db"))?,
        "Прежние данные"
    );
    assert_eq!(home.update_space(LOCAL, "Личное", Color::Blue)?.spaces[0].name, "Личное");
    let list = home.read()?;
    assert_eq!(list.current, LOCAL);
    assert_eq!(list.spaces[0].color, Color::Blue);
    assert_eq!(home.profile(LOCAL).data, local.data);
    Ok(())
}

#[test]
fn corruption_is_reported_and_survives_reload_and_edits() -> Result<()> {
    let home = test_home()?;
    home.open()?;
    let registry = home.root.join(FILE);
    for corrupt in [
        "{",
        r#"{"version":2,"current":"local","spaces":[{"id":"local","name":"Основное","color":"lilac"}]}"#,
        r#"{"version":1,"current":"local","spaces":[{"id":"local","name":"Основное","color":"lilac"},{"id":"../local","name":"Чужое","color":"blue"}]}"#,
    ] {
        fs::write(&registry, corrupt)?;
        assert!(home.open().is_err());
        assert!(home.update_space(LOCAL, "Личное", Color::Blue).is_err());
        assert_eq!(fs::read_to_string(&registry)?, corrupt);
    }
    Ok(())
}

#[test]
fn retry_keeps_the_provisioned_key_and_directory() -> Result<()> {
    let home = test_home()?;
    home.open()?;
    let mut provisioned = None;
    let failure = home.create_with("Работа", Color::Blue, |profile| {
        let key = crate::keystore::prepare(profile, true)?;
        provisioned = Some(key.value);
        fs::write(profile.data.join("keep"), b"keep")?;
        bail!("Сбой до записи в список");
    });
    assert!(failure.is_err());
    let interrupted = home.read()?;
    assert_eq!(interrupted.current, LOCAL);
    assert_eq!(interrupted.spaces.len(), 1);
    let id = interrupted.pending.unwrap().id;
    let list = home.create("Работа", Color::Blue)?;
    assert_eq!(list.current, id);
    assert!(list.pending.is_none());
    assert!(home.create(" работа ", Color::Blue).is_err());
    assert!(home.create(" ", Color::Blue).is_err());
    let profile = home.profile(&id);
    assert_eq!(fs::read(profile.data.join("keep"))?, b"keep");
    let actual = crate::keystore::prepare(&profile, false)?;
    assert!(actual.value == provisioned.unwrap());
    assert!(actual.fresh);
    let main = home.profile(LOCAL);
    private_dir(&main.data)?;
    let original = crate::keystore::prepare(&main, false)?;
    assert!(original.value != actual.value);
    assert!(!main.data.join("keep").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(profile.data.metadata()?.permissions().mode() & 0o777, 0o700);
        assert!(crate::link::socket_path(&profile.data).is_some());
    }
    assert!(!fs::read_to_string(home.root.join(FILE))?.contains(&actual.value));
    crate::keystore::confirm(&profile)?;
    assert!(!crate::keystore::prepare(&profile, false)?.fresh);
    Ok(())
}

#[test]
fn established_profile_without_key_cannot_regenerate_it() -> Result<()> {
    let home = test_home()?;
    let local = home.profile(LOCAL);
    private_dir(&local.data)?;
    fs::write(local.data.join("sema.db"), b"existing")?;
    let error = crate::keystore::prepare(&local, false).err().unwrap();
    assert!(error.is::<crate::keystore::MissingKey>());
    assert!(home.create("Работа", Color::Blue).is_ok());
    Ok(())
}
