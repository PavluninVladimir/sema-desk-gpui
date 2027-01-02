use super::*;

impl Client {
    pub(crate) fn check_openspec_owner(&self) -> Result<()> {
        let Fetched::Changed(doc, _) =
            self.screen("settings:agents~space-profile-peer", "", None)?
        else {
            return Err(anyhow!("Профиль не подтвердил, где он управляется"));
        };
        let state = doc
            .space_exchange
            .context("Сёма не сообщил состояние управления профилем")?;
        let peer = if state.profile_peer.is_empty() {
            "local"
        } else {
            &state.profile_peer
        };
        if peer != self.profile_peer() || (peer == "local" && state.profile_selected) {
            return Err(anyhow!(
                "Управляющий узел недоступен или изменился. Обновите список после подключения."
            ));
        }
        Ok(())
    }

    pub(crate) fn openspec_task(
        &self,
        project: &str,
        key: &str,
        operation: &str,
        title: &str,
    ) -> Result<String> {
        #[derive(Deserialize)]
        struct Linked {
            id: String,
        }

        let mut response = self
            .agent
            .post(&format!("{}/api/tasks/openspec", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", self.profile_peer())
            .header("X-Sema-Layout", "desk")
            .config()
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(8)))
            .build()
            .send_json(serde_json::json!({"project": project, "key": key, "operation": operation, "title": title}))?;
        check_profile_response(response.headers())?;
        match response.status().as_u16() {
            200 => {
                let task: Linked = response
                    .body_mut()
                    .with_config()
                    .limit(4096)
                    .read_json()
                    .context(
                        "Обновите Сёму на Mac и управляющем узле для связи с задачами Замысла",
                    )?;
                if task.id != format!("openspec-{key}") {
                    return Err(anyhow!(
                        "Сёма вернул неверный идентификатор связанной задачи"
                    ));
                }
                Ok(task.id)
            }
            403 | 404 | 405 => Err(anyhow!(
                "Обновите Сёму на Mac и управляющем узле для связи с задачами Замысла"
            )),
            _ => Err(anyhow!(
                "Управляющий узел не подтвердил обновление задачи Замысла"
            )),
        }
    }
}
