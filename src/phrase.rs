//! Фраза восстановления — тот же формат, что у сервера
//! (`server/internal/secret/phrase.go`): 24 знака из алфавита без похожих
//! знаков и контрольная группа, группами по четыре через дефис. Сервер
//! принимает такую фразу ключом и узнаёт опечатку по контрольной группе.

const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const BODY: usize = 24;

pub fn new_phrase() -> anyhow::Result<String> {
    let mut raw = [0u8; BODY];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("нет случайных чисел: {e}"))?;
    let body: String = raw.iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect();
    let full = format!("{body}{}", checksum(&body));
    Ok(full.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-"))
}

pub fn validate(value: &str) -> anyhow::Result<()> {
    let groups: Vec<_> = value.split('-').collect();
    anyhow::ensure!(groups.len() == 7 && groups.iter().all(|g| g.len() == 4 && g.bytes().all(|b| ALPHABET.contains(&b))),
        "Введите семь групп фразы восстановления по четыре знака через дефис");
    let flat = groups.concat();
    anyhow::ensure!(checksum(&flat[..BODY]) == flat[BODY..], "Проверьте знаки фразы восстановления");
    Ok(())
}

fn checksum(body: &str) -> String {
    let n = ALPHABET.len();
    let mut acc = [0usize; 4];
    for (i, c) in body.bytes().enumerate() {
        let v = ALPHABET.iter().position(|a| *a == c).unwrap_or(0);
        acc[i % 4] = (acc[i % 4] * 7 + v + i + 1) % n;
    }
    acc.iter().map(|a| ALPHABET[*a] as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_has_server_shape_and_valid_checksum() {
        let p = new_phrase().unwrap();
        let parts: Vec<&str> = p.split('-').collect();
        assert_eq!(parts.len(), 7);
        assert!(parts.iter().all(|g| g.len() == 4));
        let flat: String = parts.concat();
        assert_eq!(checksum(&flat[..BODY]), &flat[BODY..]);
    }

    // Значения посчитаны кодом сервера (secret.checksum), а не этим файлом:
    // контрольная группа, которую сервер не узнает, сделала бы фразу
    // «опечаткой» при восстановлении.
    #[test]
    fn checksum_matches_server() {
        assert_eq!(checksum("abcdefghjkmnpqrstuvwxyz2"), "wxyz");
        assert_eq!(checksum("k7m2p9q3r4s5t6u8v2w3x4y5"), "58p8");
    }
}
