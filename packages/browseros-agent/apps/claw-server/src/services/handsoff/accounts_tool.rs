//! `juno_accounts`: the agent's side of one-tap sign-up and the account registry.
//!
//! ```text
//!  find ──► registry: already have one? sign in instead
//!  plan ──► caps ─► login (alias / Google / Apple / passkey) ─► sign-up card in the Allow inbox
//!             └─ approved: registry entry "Being created" + gate window for this session+site
//!  password ─► generated here, saved and filled by the browser's password store (never returned)
//!  created / abandon ─► registry status, audit, gate window closed
//!  requests / resolve ─► clean-up the person asked for from the Accounts screen
//! ```

use super::{
    Handsoff,
    accounts::{
        AccountRequest, AccountStatus, AliasSetting, LoginMethod, PlannedSignup, alias_for,
        generate_password,
    },
    allow::{ItemKind, ItemState, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    profile::field_label,
    store::site_of,
    tools::{error, open_and_wait, schema, str_arg, text},
};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const ACCOUNTS_TOOL: &str = "juno_accounts";

const DESCRIPTION: &str = "Accounts the person has on sites, and creating new ones safely. Before signing up anywhere call action \"find\" (sign in if one exists), then \"plan\" with the site and why: Juno checks the person's sign-up limits, picks the login (an email alias, or Sign in with Google/Apple), and puts a sign-up card in front of the person. Only after status \"approved\" fill the form (values from juno_profile). For the password field call action \"password\" with the page id: Juno generates one, saves it in the browser's passwords and fills it; you never see or type it. One-time codes go through juno_code (you never see them); CAPTCHAs go to the person with juno_ask. After the site confirms, call \"created\" (or \"abandon\"). \"requests\" lists clean-up the person asked for (unsubscribe, cancel, delete, retire alias); report each with \"resolve\".";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        ACCOUNTS_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["find", "plan", "password", "created", "abandon", "requests", "resolve"]},
                "site": {"type": "string", "description": "URL or host of the site."},
                "why": {"type": "string", "description": "Why the account is needed, in plain words: \"Apply to Acme's Product Manager role\"."},
                "method": {"type": "string", "enum": ["email", "google", "apple", "passkey"], "description": "Prefer google, apple or passkey when the page offers it."},
                "shared": {"type": "array", "items": {"type": "string"}, "description": "Profile fields the form asks for (fullName, phone, address...)."},
                "accountId": {"type": "string"},
                "page": {"type": "integer", "minimum": 1, "description": "Page id with the sign-up form, for action password."},
                "note": {"type": "string"},
                "status": {"type": "string", "enum": ["unsubscribed", "closure_requested", "closed", "active"], "description": "For resolve: where the clean-up got to."},
                "requestId": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Accounts")
            .read_only(false)
            .destructive(false)
            .idempotent(false),
    )
}

fn method_of(value: Option<&str>) -> LoginMethod {
    match value {
        Some("google") => LoginMethod::Google,
        Some("apple") => LoginMethod::Apple,
        Some("passkey") => LoginMethod::Passkey,
        _ => LoginMethod::Email,
    }
}

fn account_json(account: &super::accounts::Account) -> Value {
    json!({
        "accountId": account.id,
        "site": account.site,
        "login": account.login,
        "method": account.method,
        "status": account.status,
        "passwordSaved": account.password_ref.is_some(),
        "request": account.request,
    })
}

pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
    browser: Option<&browseros_core::BrowserView>,
) -> CallToolResult {
    let site = str_arg(args, "site").map(|site| site_of(&site).unwrap_or(site));
    match str_arg(args, "action").as_deref() {
        Some("find") => {
            let accounts = match &site {
                Some(site) => handsoff.accounts.for_site(site).await,
                None => handsoff.accounts.registry().await.accounts,
            };
            let list: Vec<Value> = accounts.iter().map(account_json).collect();
            text(
                json!({"accounts": list}),
                if list.is_empty() {
                    "No account on record. If the site needs one, call action \"plan\"."
                } else {
                    "Sign in with an existing account rather than creating another."
                },
            )
        }
        Some("plan") => plan(handsoff, session, agent, args, site).await,
        Some("password") => password(handsoff, session, args, browser).await,
        Some("created" | "abandon") => {
            let created = str_arg(args, "action").as_deref() == Some("created");
            let Some(id) = str_arg(args, "accountId") else {
                return error("juno_accounts: \"accountId\" is required.");
            };
            let note = str_arg(args, "note");
            let Some(account) = handsoff
                .accounts
                .update(&id, |account| {
                    account.status = if created {
                        AccountStatus::Active
                    } else {
                        AccountStatus::Abandoned
                    };
                    account.history.push(super::accounts::HistoryNote {
                        at_ms: super::store::now_ms(),
                        note: note.unwrap_or_else(|| {
                            if created {
                                "Account created".into()
                            } else {
                                "Sign-up not finished".into()
                            }
                        }),
                    });
                })
                .await
            else {
                return error(format!("juno_accounts: no account {id}."));
            };
            record(
                handsoff,
                &account.site,
                session,
                agent,
                if created {
                    format!("Created account {} on {}", account.login, account.site)
                } else {
                    format!("Stopped sign-up on {}", account.site)
                },
                "agent",
            );
            text(account_json(&account), "Registry updated.")
        }
        Some("requests") => {
            let list: Vec<Value> = handsoff
                .accounts
                .requests()
                .await
                .iter()
                .map(|account| {
                    let mut value = account_json(account);
                    value["asked"] = json!(account.request.map(AccountRequest::label));
                    value
                })
                .collect();
            text(
                json!({"requests": list}),
                "Do each on the site, then report it with action \"resolve\". Account deletion and cancellation still show the person an approval when you press the final button.",
            )
        }
        Some("resolve") => {
            let Some(id) = str_arg(args, "accountId") else {
                return error("juno_accounts resolve: \"accountId\" is required.");
            };
            let status = match str_arg(args, "status").as_deref() {
                Some("unsubscribed") => Some(AccountStatus::Unsubscribed),
                Some("closure_requested") => Some(AccountStatus::ClosureRequested),
                Some("closed") => Some(AccountStatus::Closed),
                Some("active") => Some(AccountStatus::Active),
                _ => None,
            };
            let note = str_arg(args, "note").unwrap_or_else(|| "Clean-up done".into());
            let Some(account) = handsoff
                .accounts
                .update(&id, |account| {
                    if let Some(status) = status {
                        account.status = status;
                    }
                    account.request = None;
                    account.history.push(super::accounts::HistoryNote {
                        at_ms: super::store::now_ms(),
                        note: note.clone(),
                    });
                })
                .await
            else {
                return error(format!("juno_accounts: no account {id}."));
            };
            record(
                handsoff,
                &account.site,
                session,
                agent,
                format!("{note} ({})", account.site),
                "agent",
            );
            text(account_json(&account), "Registry updated.")
        }
        _ => error(
            "juno_accounts: action must be find, plan, password, created, abandon, requests or resolve.",
        ),
    }
}

fn record(handsoff: &Handsoff, site: &str, session: &str, agent: &str, action: String, by: &str) {
    let mut record = AuditRecord::new(AuditEvent::AccountChanged, action, by);
    record.site = Some(site.to_string());
    record.session = Some(session.to_string());
    record.agent = Some(agent.to_string());
    handsoff.audit.record(&record);
}

async fn plan(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
    site: Option<String>,
) -> CallToolResult {
    let (Some(site), Some(why)) = (site, str_arg(args, "why")) else {
        return error("juno_accounts plan: \"site\" and \"why\" are required.");
    };
    if let Err(refusal) = handsoff
        .accounts
        .check_caps(&site, super::store::now_ms())
        .await
    {
        let status = match refusal {
            super::accounts::Refusal::Exists { .. } => "exists",
            _ => "capped",
        };
        let mut value = json!({"status": status});
        if let super::accounts::Refusal::Exists { account, login } = &refusal {
            value["accountId"] = json!(account);
            value["login"] = json!(login);
        }
        return text(value, refusal.message());
    }
    let errand = handsoff.errand_for_session(session).await;
    let method = method_of(str_arg(args, "method").as_deref());
    let shared: Vec<String> = args
        .get("shared")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let vault = handsoff.profile.vault().await;
    let email = vault.profile.fields.get("email").map(String::as_str);
    let login = match method {
        LoginMethod::Google => format!(
            "Sign in with Google ({})",
            email.unwrap_or("your Google account")
        ),
        LoginMethod::Apple => "Sign in with Apple".to_string(),
        LoginMethod::Passkey => "Passkey on this computer".to_string(),
        LoginMethod::Email => {
            let setting = handsoff.accounts.settings().await.alias;
            match alias_for(&setting, email, &site) {
                Some(login) => login,
                None => {
                    // iCloud Hide My Email (or no email at all): the person makes the address.
                    let headline = if setting == AliasSetting::Icloud {
                        format!("Make a Hide My Email address for {site} and paste it here")
                    } else {
                        format!("Which email should your {site} account use?")
                    };
                    let item = open_and_wait(
                        handsoff,
                        OpenItem {
                            kind: Some(ItemKind::Answer),
                            fingerprint: format!("alias:{site}"),
                            headline,
                            detail: Some(format!("For a new account: {why}")),
                            site: Some(site.clone()),
                            errand: errand.clone(),
                            agent: agent.to_string(),
                            session: session.to_string(),
                            ..OpenItem::default()
                        },
                    )
                    .await;
                    match (item.state, item.answer) {
                        (ItemState::Approved | ItemState::Done, Some(answer))
                            if answer.contains('@') =>
                        {
                            answer.trim().to_string()
                        }
                        (ItemState::Pending | ItemState::Later, _) => {
                            return text(
                                json!({"status": "awaiting_person", "requestId": item.id}),
                                "The person is choosing the email for this account. Call plan again later, and work on other sites meanwhile.",
                            );
                        }
                        _ => {
                            return text(
                                json!({"status": "declined"}),
                                "The person did not give an email for this site. Skip it.",
                            );
                        }
                    }
                }
            }
        }
    };
    let mut values = vec![
        LabelledValue {
            label: "Login".into(),
            value: login.clone(),
        },
        LabelledValue {
            label: "Why".into(),
            value: why.clone(),
        },
    ];
    if !shared.is_empty() {
        values.push(LabelledValue {
            label: "Shares".into(),
            value: shared
                .iter()
                .map(|field| field_label(field))
                .collect::<Vec<_>>()
                .join(", "),
        });
    }
    if method == LoginMethod::Email {
        values.push(LabelledValue {
            label: "Password".into(),
            value: "Generated and saved in your browser; the agent never sees it".into(),
        });
    }
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint: format!("signup:{session}:{site}"),
            headline: format!("Create an account on {site}?"),
            detail: Some(why.clone()),
            values,
            cannot_undo: Some(format!(
                "Creates an account in your name on {site}. You can ask Juno to close it later from Accounts."
            )),
            site: Some(site.clone()),
            errand: errand.clone(),
            agent: agent.to_string(),
            session: session.to_string(),
            remember_options: vec![Remember::Once],
            ..OpenItem::default()
        },
    )
    .await;
    match item.state {
        ItemState::Approved => {
            let account = handsoff
                .accounts
                .approve(PlannedSignup {
                    site: site.clone(),
                    login,
                    method,
                    why,
                    shared,
                    agent: agent.to_string(),
                    session: session.to_string(),
                    errand,
                })
                .await;
            let mut audit = AuditRecord::new(
                AuditEvent::Approved,
                format!("Sign up on {site} as {}", account.login),
                "person",
            );
            audit.site = Some(site);
            audit.session = Some(session.to_string());
            audit.agent = Some(agent.to_string());
            audit.item = Some(item.id);
            handsoff.audit.record(&audit);
            let mut value = account_json(&account);
            value["status"] = json!("approved");
            text(
                value,
                match method {
                    LoginMethod::Email => {
                        "Approved. Fill the form with juno_profile values and this login; for the password field call action \"password\" with the page id. The site's Create account button will go through. Then call \"created\"."
                    }
                    _ => {
                        "Approved. Use the page's sign-in button for this method; the person may need to confirm on their phone (juno_ask kind \"sign_in\" if so). Then call \"created\"."
                    }
                },
            )
        }
        ItemState::Declined => text(
            json!({"status": "declined"}),
            "The person declined this sign-up. Skip the site.",
        ),
        _ => text(
            json!({"status": "awaiting_approval", "requestId": item.id}),
            "The sign-up card is with the person. Call plan again with the same site to keep waiting; work on other sites meanwhile.",
        ),
    }
}

async fn password(
    handsoff: &Handsoff,
    session: &str,
    args: &Value,
    browser: Option<&browseros_core::BrowserView>,
) -> CallToolResult {
    let Some(id) = str_arg(args, "accountId") else {
        return error("juno_accounts password: \"accountId\" is required.");
    };
    let Some(page) = args
        .get("page")
        .and_then(Value::as_u64)
        .and_then(|page| u32::try_from(page).ok())
    else {
        return error("juno_accounts password: \"page\" is required.");
    };
    let Some(account) = handsoff.accounts.get(&id).await else {
        return error(format!("juno_accounts: no account {id}."));
    };
    if account.status != AccountStatus::Creating
        || account.approved_session.as_deref() != Some(session)
        || account.method != LoginMethod::Email
    {
        return error(
            "juno_accounts password: only for an email sign-up the person approved for you, while it is being created.",
        );
    }
    let Some(browser) = browser else {
        return error("juno_accounts password: the browser is not connected.");
    };
    let page = browseros_core::PageId(page);
    if let Some(saved) = account.password_ref.clone() {
        // Already generated (a confirm field, or a form that reloaded): fill the same one.
        return match browser
            .fill_credential(
                page,
                browseros_core::credentials::CredentialSource::Saved {
                    credential_id: saved.clone(),
                },
            )
            .await
        {
            Ok(outcome) => text(
                json!({"status": "filled", "credentialId": saved, "filledFields": outcome.filled_fields}),
                "Filled the saved password again.",
            ),
            Err(failure) => error(format!(
                "Could not fill the saved password ({}). Ask the person with juno_ask kind \"sign_in\".",
                failure.message
            )),
        };
    }
    let password = match generate_password() {
        Ok(password) => password,
        Err(failure) => return error(format!("juno_accounts password: {failure}")),
    };
    // The password goes straight from here into the browser's password store; only its id
    // comes back, so it never reaches the agent, a log, or the registry file.
    let saved = match browser
        .add_credential(page.clone(), account.login.clone(), password)
        .await
    {
        Ok(outcome) => outcome.credential.credential_id,
        Err(failure) => {
            return error(format!(
                "Could not save a password for this page ({}). Ask the person to set one with juno_ask kind \"sign_in\".",
                failure.message
            ));
        }
    };
    let filled = browser
        .fill_credential(
            page,
            browseros_core::credentials::CredentialSource::Saved {
                credential_id: saved.clone(),
            },
        )
        .await;
    handsoff
        .accounts
        .update(&id, |account| {
            account.password_ref = Some(saved.clone());
            account.history.push(super::accounts::HistoryNote {
                at_ms: super::store::now_ms(),
                note: "Password generated and saved in the browser".into(),
            });
        })
        .await;
    match filled {
        Ok(outcome) => text(
            json!({"status": "saved_and_filled", "credentialId": saved, "filledFields": outcome.filled_fields}),
            "Password saved in the browser and filled. If a confirm-password field is still empty, call this again: it fills the same saved password.",
        ),
        Err(failure) => text(
            json!({"status": "saved", "credentialId": saved}),
            format!(
                "Password saved in the browser but not filled ({}). Use the credentials tool action fill with this credentialId.",
                failure.message
            ),
        ),
    }
}
