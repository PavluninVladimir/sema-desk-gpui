use gpui_kit::{Entity, component::input::InputState};

pub(super) const SCREEN: &str = "files";

#[derive(Default)]
pub(super) struct Search {
    pub(super) input: Option<Entity<InputState>>,
    query: String,
}

impl Search {
    pub(super) fn set_query(&mut self, query: &str) {
        self.query = query.trim().to_owned();
    }

    pub(super) fn query_for(&self, screen: &str) -> &str {
        if screen == SCREEN { &self.query } else { "" }
    }

    pub(super) fn visit(&mut self, screen: &str) {
        if screen != SCREEN {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SCREEN, Search};
    use crate::{api::Client, link::Endpoint};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };

    #[test]
    fn query_is_trimmed_scoped_and_reset_on_exit() {
        let mut search = Search::default();
        search.set_query("  акт сдачи  ");
        assert_eq!(search.query_for(SCREEN), "акт сдачи");
        assert!(search.query_for("inbox").is_empty());
        search.visit(SCREEN);
        assert_eq!(search.query_for(SCREEN), "акт сдачи");
        search.set_query("   ");
        assert!(search.query_for(SCREEN).is_empty());
        search.set_query("новый запрос");
        search.visit("tasks:personal");
        search.visit(SCREEN);
        assert!(search.query_for(SCREEN).is_empty());
    }

    #[test]
    fn screen_requests_keep_the_filter_and_omit_a_cleared_query() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut paths = Vec::new();
            for mut stream in listener.incoming().take(3).map(Result::unwrap) {
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let request = lines.next().unwrap().unwrap();
                paths.push(request.split_whitespace().nth(1).unwrap().to_owned());
                assert!(lines.any(|line| line.unwrap().is_empty()));
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            }
            paths
        });
        let client = Client::new(&Endpoint::Port(port), "fixture-desk-key");
        let mut search = Search::default();
        search.set_query(" fixture&name ");
        for filter in ["mail", "upload"] {
            search.visit(SCREEN);
            client
                .screen_query(SCREEN, filter, search.query_for(SCREEN), None)
                .unwrap();
        }
        search.set_query("");
        client
            .screen_query(SCREEN, "upload", search.query_for(SCREEN), None)
            .unwrap();
        assert_eq!(
            server.join().unwrap(),
            [
                "/api/ui?screen=files&search=fixture%26name&filter=mail",
                "/api/ui?screen=files&search=fixture%26name&filter=upload",
                "/api/ui?screen=files&filter=upload",
            ]
        );
    }
}
