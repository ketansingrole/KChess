use serde_json::{Value, json};

fn failed(status: u16, error: &str) -> (u16, Value) {
    (status, json!({ "error": error }))
}

fn ok() -> (u16, Value) {
    (200, json!({ "ok": true }))
}

#[derive(Clone, Debug)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub open: bool,
    pub password: Option<String>,
    pub leaders: Vec<String>,
    pub members: Vec<(String, i64)>,
    pub requests: Vec<Request>,
    pub accepts_after: Option<i64>,
}

impl Team {
    pub fn is_member(&self, user: &str) -> bool {
        self.members.iter().any(|(name, _)| name == user)
    }

    fn json(&self, viewer: Option<&str>) -> Value {
        let leaders: Vec<Value> = self.leaders.iter().map(|name| light_user(name)).collect();
        let joined = viewer.is_some_and(|viewer| self.is_member(viewer));
        let requested = viewer.is_some_and(|viewer| {
            !joined && self.requests.iter().any(|request| request.user == viewer)
        });
        json!({
            "id": self.id, "name": self.name, "description": format!("The {} team.", self.name),
            "open": self.open, "leader": light_user(&self.leaders[0]),
            "nbMembers": self.members.len(), "leaders": leaders, "joined": joined,
            "requested": requested,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub user: String,
    pub date: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Teams {
    pub teams: Vec<Team>,
}

fn light_user(name: &str) -> Value {
    json!({ "name": name, "id": name.to_lowercase() })
}

pub fn field(text: &str, key: &str) -> Option<String> {
    reqwest::Url::parse(&format!("https://lichess.test/?{text}"))
        .expect("a form")
        .query_pairs()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
}

impl Teams {
    pub fn team(&self, id: &str) -> Option<&Team> {
        self.teams.iter().find(|team| team.id == id)
    }

    pub fn tick(&mut self, now: i64) {
        for team in &mut self.teams {
            let Some(after) = team.accepts_after else {
                continue;
            };
            let (due, waiting): (Vec<Request>, Vec<Request>) = std::mem::take(&mut team.requests)
                .into_iter()
                .partition(|request| request.date + after <= now);
            team.requests = waiting;
            for request in due {
                team.members.push((request.user, request.date + after));
            }
        }
    }

    fn team_mut(&mut self, id: &str) -> Option<&mut Team> {
        self.teams.iter_mut().find(|team| team.id == id)
    }

    pub fn routes(path: &str) -> bool {
        path.starts_with("/api/team/") || path.starts_with("/team/")
    }

    pub fn answer(
        &mut self,
        user: Option<&str>,
        method: &str,
        path: &str,
        body: &str,
        now: i64,
    ) -> (u16, Value) {
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (method, parts.as_slice()) {
            ("GET", ["api", "team", id]) => match self.team(id) {
                Some(team) => (200, team.json(user)),
                None => failed(404, "Not found"),
            },
            ("POST", ["team", id, "join"]) => {
                let Some(user) = user else {
                    return failed(401, "Unauthorized");
                };
                let Some(team) = self.team_mut(id) else {
                    return failed(404, "Not found");
                };
                if team.open {
                    let password = field(body, "password").unwrap_or_default();
                    if team.password.as_deref().unwrap_or("") != password {
                        return failed(400, "This team requires a password.");
                    }
                    if !team.is_member(user) {
                        team.members.push((user.to_string(), now));
                    }
                    return ok();
                }
                if field(body, "message").is_none() {
                    return failed(400, "This team requires confirmation.");
                }
                let asked = team.requests.iter().any(|request| request.user == user);
                if !team.is_member(user) && !asked {
                    team.requests.push(Request {
                        user: user.to_string(),
                        date: now,
                    });
                }
                ok()
            }
            _ => failed(404, "Not found"),
        }
    }
}
