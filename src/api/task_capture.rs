use super::*;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Preview {
    pub title: String,
    pub project: String,
    pub project_name: String,
    pub due: String,
    pub time: String,
    pub zone: String,
    pub priority: u8,
    pub tags: Option<Vec<String>>,
    pub token: String,
    pub saved: bool,
    pub error: String,
}

#[derive(Debug)]
pub(crate) struct Rejected(String);
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

impl Client {
    pub(crate) fn task_capture(&self, screen: &str, text: &str, token: &str) -> Result<Preview> {
        let mut response = self
            .agent
            .post(&format!("{}/api/tasks/quick", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("X-Sema-Profile-Peer", &self.profile_peer)
            .header("X-Sema-Layout", "desk")
            .header("X-Sema-TZ", &self.tz)
            .config()
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(8)))
            .build()
            .send_json(serde_json::json!({"screen":screen,"text":text,"token":token}))?;
        check_profile_response(response.headers())?;
        let status = response.status().as_u16();
        let data: Preview = response.body_mut().with_config().limit(65536).read_json()?;
        if status != 200 || !data.error.is_empty() {
            return Err(Rejected(
                if data.error.is_empty() {
                    "Не удалось разобрать задачу"
                } else {
                    &data.error
                }
                .to_owned(),
            )
            .into());
        }
        if data.title.is_empty()
            || (token.is_empty() && data.token.is_empty())
            || data.saved == token.is_empty()
        {
            return Err(anyhow!("Не получено подтверждение от Сёмы"));
        }
        Ok(data)
    }
}
