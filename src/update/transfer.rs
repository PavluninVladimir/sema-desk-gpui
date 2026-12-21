use super::{Progress, VERSION};
use anyhow::{Context, Result, bail};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

#[derive(Debug)]
pub struct InterruptedDownload;
impl std::fmt::Display for InterruptedDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Не удалось скачать обновление за три попытки. Проверьте соединение и повторите загрузку. Текущая версия осталась на месте.")
    }
}
impl std::error::Error for InterruptedDownload {}

pub(super) fn copy_archive(
    mut reader: impl Read,
    mut file: impl Write,
    mut received: u64,
    total: Option<u64>,
    limit: u64,
    mut report: impl FnMut(Progress),
) -> Result<()> {
    let mut buffer = [0; 64 * 1024];
    report(Progress::Download { received, total });
    loop {
        let n = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(InterruptedDownload.into()),
        };
        if received + n as u64 > total.unwrap_or(limit).min(limit) {
            bail!("Размер обновления не соответствует ответу сервера.")
        }
        file.write_all(&buffer[..n])
            .context("Не удалось сохранить обновление на диске.")?;
        received += n as u64;
        report(Progress::Download { received, total });
    }
    if received == 0 || total.is_some_and(|size| size != received) {
        return Err(InterruptedDownload.into());
    }
    Ok(())
}

fn range_total(value: &str, offset: u64, part: Option<u64>, known: Option<u64>) -> Option<u64> {
    let (interval, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = interval.split_once('-')?;
    let total = total.parse::<u64>().ok()?;
    (offset > 0
        && first.parse::<u64>().ok()? == offset
        && total > offset
        && last.parse::<u64>().ok()? == total - 1
        && known.is_none_or(|n| n == total)
        && part.is_none_or(|n| n == total - offset))
    .then_some(total)
}

pub(super) fn download(url: &str, to: &Path, report: impl FnMut(Progress)) -> Result<()> {
    // Тайм-аут чтения начинает отсчёт заново после каждой порции данных.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_resolve(Some(Duration::from_secs(30)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(90)))
        .timeout_per_write(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    fetch(&agent, url, to, report, Duration::from_secs(1))
}

fn fetch(
    agent: &ureq::Agent,
    url: &str,
    to: &Path,
    mut report: impl FnMut(Progress),
    delay: Duration,
) -> Result<()> {
    let limit = if to.ends_with("SHA256SUMS") {
        1024 * 1024
    } else {
        1024 * 1024 * 1024
    };
    let mut total = None;
    let mut file = std::fs::File::create(to).context("Не удалось создать файл обновления.")?;
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(delay * attempt);
        }
        let start = file.metadata()?.len();
        let mut req = agent
            .get(url)
            .header("User-Agent", &format!("SemaDesk/{VERSION}"))
            .header("Accept-Encoding", "identity");
        if start > 0 {
            req = req.header("Range", format!("bytes={start}-"));
        }
        let Ok(mut response) = req.call() else {
            continue;
        };
        let length = response.body().content_length();
        let offset = match response.status().as_u16() {
            200 => {
                if start != 0 {
                    file = std::fs::File::create(to)?;
                }
                total = length;
                0
            }
            206 => {
                total = Some(
                    response
                        .headers()
                        .get("Content-Range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| range_total(v, start, length, total))
                        .context("Сервер прислал неверную часть файла. Обновление остановлено.")?,
                );
                start
            }
            416 if start > 0 => {
                file = std::fs::File::create(to)?;
                total = None;
                continue;
            }
            408 | 429 | 500..=599 => continue,
            code => bail!("Сервер обновлений вернул ошибку {code}. Попробуйте позже."),
        };
        if total.is_some_and(|n| n > limit) {
            bail!("Слишком большой файл обновления.")
        }
        match copy_archive(
            response.body_mut().as_reader(),
            &mut file,
            offset,
            total,
            limit,
            &mut report,
        ) {
            Err(e) if e.is::<InterruptedDownload>() => continue,
            res => return res,
        }
    }
    Err(InterruptedDownload.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };
    fn simulated(responses: Vec<&'static str>) -> (Result<()>, Vec<u8>, Vec<String>, Vec<u64>) {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/archive", socket.local_addr().unwrap());
        let addr = socket.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let mut requests = vec![];
            for response in responses {
                let (mut stream, _) = socket.accept().unwrap();
                let request = BufReader::new(&stream)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_lowercase();
                if request.is_empty() {
                    break;
                }
                requests.push(request);
                stream
                    .write_all(format!("HTTP/1.1 {response}").as_bytes())
                    .unwrap();
            }
            requests
        });
        let file = std::env::temp_dir().join(format!(
            "desk-transfer-{}-{}",
            std::process::id(),
            addr.port()
        ));
        let mut progress = vec![];
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build()
            .into();
        let result = fetch(
            &agent,
            &url,
            &file,
            |p| {
                if let Progress::Download { received, .. } = p {
                    progress.push(received)
                }
            },
            Duration::ZERO,
        );
        let _ = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(100));
        let requests = t.join().unwrap();
        let data = std::fs::read(&file).unwrap();
        std::fs::remove_file(file).unwrap();
        (result, data, requests, progress)
    }
    const CUT: &str = "200 OK\r\nConnection: close\r\nContent-Length: 6\r\n\r\nabc";
    #[test]
    fn resumes_after_disconnect() {
        let (r, data, req, p) = simulated(vec![
            CUT,
            "206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef",
        ]);
        r.unwrap();
        assert_eq!(data, b"abcdef");
        assert!(req[1].contains("range: bytes=3-"));
        assert_eq!(p.last(), Some(&6));
        assert!(p.windows(2).all(|x| x[0] <= x[1]));
    }
    #[test]
    fn full_reply_replaces_prefix() {
        let (r, data, _, _) = simulated(vec![CUT, "200 OK\r\nContent-Length: 6\r\n\r\nxxyyzz"]);
        r.unwrap();
        assert_eq!(data, b"xxyyzz");
    }
    #[test]
    fn refuses_wrong_range() {
        let (r, data, _, _) = simulated(vec![
            CUT,
            "206 Partial Content\r\nContent-Range: bytes 2-4/5\r\nContent-Length: 3\r\n\r\ndef",
        ]);
        assert!(r.is_err());
        assert_eq!(data, b"abc");
        assert_eq!(range_total("bytes 3-7/8", 3, Some(5), Some(6)), None);
    }
    #[test]
    fn bounded_and_readable() {
        let (r, _, req, _) = simulated(vec![CUT; 3]);
        assert_eq!(req.len(), 3);
        assert!(r.unwrap_err().is::<InterruptedDownload>());
    }
}
