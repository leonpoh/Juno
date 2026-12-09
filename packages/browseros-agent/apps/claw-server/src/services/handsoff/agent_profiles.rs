//! Separate browser profiles: the person can have an agent, or one errand, work in its own
//! browser profile, with its own cookies and logins, apart from their own signed-in profile.
//!
//! BrowserOS already scopes every call to one profile per task (`browser_target`), and a task
//! with no selection works in the person's Default profile. What Juno adds is that the *person*
//! chooses, and the gate holds the agent to it:
//!
//! ```text
//!  person: Agents page ─► ProfileAssignments ("agent:Researcher" → Research profile)
//!  every browser call ─► handsoff_gate ─► check(): is this task bound to that profile?
//!      no  ─► refused, with the exact browser_target set call to make
//!      yes ─► on to the consent gate as usual
//! ```
//!
//! An errand's profile wins over its agent's; a sub-agent ("parent/child") follows its parent.
//! Agents can't pick another profile or clear back to Default themselves.

use super::store::JsonStore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use tokio::sync::{Mutex, watch};

const ASSIGNMENTS_FILE: &str = "browser-profiles.json";

/// Tools that choose or prepare the task's profile; checked by what they ask for.
const MANAGEMENT_TOOLS: [&str; 2] = ["browser_target", "browser_profiles"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignedProfile {
    /// BrowserOS's native `browserProfileId`.
    pub id: String,
    /// The profile's name, as the person sees it in the browser.
    pub name: String,
}

/// Who a profile is assigned to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    Agent(String),
    Errand(String),
}

impl Subject {
    fn key(&self) -> String {
        match self {
            Self::Agent(name) => format!("agent:{name}"),
            Self::Errand(id) => format!("errand:{id}"),
        }
    }
}

/// The profile a call must work in, and why ("for Researcher", "for this errand").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Required {
    pub profile: AssignedProfile,
    pub because: String,
}

pub struct ProfileAssignments {
    store: JsonStore,
    map: Mutex<BTreeMap<String, AssignedProfile>>,
    /// Whether any assignment exists. BrowserOS lists profile choice to agents only on some
    /// plans; once the person gives an agent its own profile, Juno makes it available
    /// (`AppState::withheld_features`) and connected agents are told their tool list changed.
    in_use: watch::Sender<bool>,
}

impl ProfileAssignments {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let map = store
            .load::<BTreeMap<String, AssignedProfile>>(ASSIGNMENTS_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            in_use: watch::Sender::new(!map.is_empty()),
            store,
            map: Mutex::new(map),
        }
    }

    #[must_use]
    pub fn in_use(&self) -> bool {
        *self.in_use.borrow()
    }

    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<bool> {
        self.in_use.subscribe()
    }

    /// Assigns a profile, or (`None`) returns the subject to the person's own Default profile.
    pub async fn set(&self, subject: &Subject, profile: Option<AssignedProfile>) {
        let mut map = self.map.lock().await;
        match profile {
            Some(profile) => {
                map.insert(subject.key(), profile);
            }
            None => {
                map.remove(&subject.key());
            }
        }
        if let Err(error) = self.store.save(ASSIGNMENTS_FILE, &*map) {
            tracing::warn!(%error, "could not save browser profile assignments");
        }
        self.in_use.send_if_modified(|in_use| {
            let changed = *in_use != !map.is_empty();
            *in_use = !map.is_empty();
            changed
        });
    }

    pub async fn of(&self, subject: &Subject) -> Option<AssignedProfile> {
        self.map.lock().await.get(&subject.key()).cloned()
    }

    /// Every agent's assignment, by agent name.
    pub async fn agents(&self) -> BTreeMap<String, AssignedProfile> {
        self.map
            .lock()
            .await
            .iter()
            .filter_map(|(key, profile)| {
                key.strip_prefix("agent:")
                    .map(|name| (name.to_string(), profile.clone()))
            })
            .collect()
    }

    /// Every errand's assignment, by errand id.
    pub async fn errands(&self) -> BTreeMap<String, AssignedProfile> {
        self.map
            .lock()
            .await
            .iter()
            .filter_map(|(key, profile)| {
                key.strip_prefix("errand:")
                    .map(|id| (id.to_string(), profile.clone()))
            })
            .collect()
    }

    /// The profile this agent's calls must use: the errand's, else the agent's, else its
    /// parent's. `None` means the person's own Default profile, as in plain BrowserOS.
    pub async fn required(&self, agent: &str, errand: Option<&str>) -> Option<Required> {
        let map = self.map.lock().await;
        if let Some(errand) = errand
            && let Some(profile) = map.get(&Subject::Errand(errand.to_string()).key())
        {
            return Some(Required {
                profile: profile.clone(),
                because: "this errand".into(),
            });
        }
        let parent = agent.split('/').next().unwrap_or(agent);
        [agent, parent].into_iter().find_map(|name| {
            map.get(&Subject::Agent(name.to_string()).key())
                .map(|profile| Required {
                    profile: profile.clone(),
                    because: name.to_string(),
                })
        })
    }
}

fn arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Whether a call may go ahead given the profile it must use and the profile its task is bound
/// to now (`bound`, a `browserProfileId`; `None` means the Default profile). Pure, for tests.
pub fn check(
    tool: &str,
    args: &Value,
    required: &Required,
    bound: Option<&str>,
) -> Result<(), String> {
    let profile = &required.profile;
    let names_other = |args: &Value| {
        let by_id = arg(args, "browserProfileId").is_some_and(|id| id != profile.id);
        let by_name = arg(args, "name").is_some_and(|name| name != profile.name);
        by_id || by_name
    };
    let setup = format!(
        "browser_target set with browserProfileId \"{}\" (then browser_profiles load and windows create if a call says the profile isn't loaded or has no window)",
        profile.id
    );
    if MANAGEMENT_TOOLS.contains(&tool) {
        return match (tool, arg(args, "action")) {
            ("browser_target", Some("clear")) => Err(format!(
                "Not allowed: the person has {} work in the browser profile \"{}\", not their own. Stay in it; to move, ask the person.",
                required.because, profile.name
            )),
            ("browser_target", Some("set")) | ("browser_profiles", Some("load"))
                if names_other(args) =>
            {
                Err(format!(
                    "Not allowed: the person has {} work in the browser profile \"{}\". Use {setup}.",
                    required.because, profile.name
                ))
            }
            _ => Ok(()),
        };
    }
    if bound == Some(profile.id.as_str()) {
        return Ok(());
    }
    Err(format!(
        "Not yet: the person has {} work in its own browser profile \"{}\", apart from their signed-in one, and this task isn't in it. Nothing was done. First call {setup}, then repeat this call.",
        required.because, profile.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn research() -> AssignedProfile {
        AssignedProfile {
            id: "prof-r".into(),
            name: "Research".into(),
        }
    }

    #[tokio::test]
    async fn errand_beats_agent_and_sub_agents_follow_their_parent() {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let assignments = ProfileAssignments::open(JsonStore::at(dir.path().to_path_buf()));
        assert!(assignments.required("Claude", None).await.is_none());
        assert!(!assignments.in_use());
        assignments
            .set(&Subject::Agent("Claude".into()), Some(research()))
            .await;
        let shop = AssignedProfile {
            id: "prof-s".into(),
            name: "Shopping".into(),
        };
        assignments
            .set(&Subject::Errand("e1".into()), Some(shop.clone()))
            .await;
        assert_eq!(
            assignments
                .required("Claude/apply", None)
                .await
                .map(|r| r.profile),
            Some(research())
        );
        assert_eq!(
            assignments
                .required("Claude", Some("e1"))
                .await
                .map(|r| r.profile),
            Some(shop)
        );
        // Kept across restarts; cleared back to Default.
        let again = ProfileAssignments::open(JsonStore::at(dir.path().to_path_buf()));
        assert_eq!(again.agents().await.len(), 1);
        assert!(again.in_use());
        again.set(&Subject::Agent("Claude".into()), None).await;
        assert!(again.required("Claude", None).await.is_none());
    }

    #[test]
    fn a_task_must_be_bound_to_its_profile_and_cannot_leave_it() {
        let required = Required {
            profile: research(),
            because: "Researcher".into(),
        };
        // Page work outside the profile is refused with the call that fixes it.
        let refused = check("snapshot", &json!({}), &required, None)
            .err()
            .unwrap_or_default();
        assert!(refused.contains("browserProfileId \"prof-r\""));
        assert!(check("act", &json!({}), &required, Some("Default-id")).is_err());
        assert!(check("act", &json!({}), &required, Some("prof-r")).is_ok());
        // Choosing its own profile is fine; another one, or back to Default, isn't.
        assert!(
            check(
                "browser_target",
                &json!({"action": "set", "browserProfileId": "prof-r"}),
                &required,
                None
            )
            .is_ok()
        );
        assert!(
            check(
                "browser_target",
                &json!({"action": "set", "name": "Research"}),
                &required,
                None
            )
            .is_ok()
        );
        assert!(
            check(
                "browser_target",
                &json!({"action": "set", "name": "Person 1"}),
                &required,
                None
            )
            .is_err()
        );
        assert!(
            check(
                "browser_target",
                &json!({"action": "clear"}),
                &required,
                Some("prof-r")
            )
            .is_err()
        );
        assert!(
            check(
                "browser_profiles",
                &json!({"action": "load", "browserProfileId": "x"}),
                &required,
                None
            )
            .is_err()
        );
        assert!(
            check(
                "browser_profiles",
                &json!({"action": "list"}),
                &required,
                None
            )
            .is_ok()
        );
    }
}
