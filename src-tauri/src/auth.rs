use crate::{
    storage::{Account, AccountMode, Profile, Store},
    util::{http, now, string},
};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::{thread, time::Duration};

const AUTH: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
pub struct Session {
    pub account: Account,
    pub token: String,
    pub expiry: i64,
}
/// Resolved game identity for Premium authentication or local Offline play.
pub struct LaunchAccount {
    pub name: String,
    pub uuid: String,
    pub token: String,
    pub mode: AccountMode,
}

pub fn launch_account(
    store: &Store,
    profile: &Profile,
    session: Option<&Session>,
) -> Result<LaunchAccount> {
    let selection = store.account_selection()?;
    match selection.mode {
        AccountMode::Premium => {
            let session = session
                .filter(|session| {
                    session.expiry > now() && !session.token.is_empty() && session.token != "0"
                })
                .ok_or_else(|| anyhow::anyhow!("Sign in to Microsoft before playing"))?;
            Ok(LaunchAccount {
                name: session.account.name.clone(),
                uuid: session.account.uuid.clone(),
                token: session.token.clone(),
                mode: AccountMode::Premium,
            })
        }
        AccountMode::Offline => {
            let offline = selection
                .offline
                .ok_or_else(|| anyhow::anyhow!("Create an offline profile first"))?;
            if !profile.installed {
                bail!("Offline play requires a fully installed Minecraft profile");
            }
            Ok(LaunchAccount {
                name: offline.name,
                uuid: offline.uuid,
                token: "0".into(),
                mode: AccountMode::Offline,
            })
        }
    }
}

pub fn login(client_id: &str, notify: impl Fn(&Value)) -> Result<Session> {
    if uuid::Uuid::parse_str(client_id).is_err() {
        bail!("Configure an approved Microsoft application client ID");
    }
    let client = http()?;
    let code: Value = client
        .post(format!("{AUTH}/devicecode"))
        .form(&[("client_id", client_id), ("scope", "XboxLive.signin")])
        .send()?
        .error_for_status()?
        .json()?;
    notify(&json!({"code":string(&code,"user_code")?, "url":string(&code,"verification_uri")?}));
    let deadline = now() + code["expires_in"].as_i64().unwrap_or(900);
    let mut interval = code["interval"].as_u64().unwrap_or(5);
    let microsoft = loop {
        if now() >= deadline {
            bail!("Device code expired");
        }
        thread::sleep(Duration::from_secs(interval));
        let result: Value = client
            .post(format!("{AUTH}/token"))
            .form(&[
                ("client_id", client_id),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", string(&code, "device_code")?),
            ])
            .send()?
            .json()?;
        match result["error"].as_str() {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                interval += 5;
                continue;
            }
            Some(e) => bail!("Microsoft sign-in: {e}"),
            None => break result,
        }
    };
    let xbox:Value=client.post("https://user.auth.xboxlive.com/user/authenticate").json(&json!({"Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":format!("d={}",string(&microsoft,"access_token")?)},"RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT"})).send()?.error_for_status()?.json()?;
    let xsts:Value=client.post("https://xsts.auth.xboxlive.com/xsts/authorize").json(&json!({"Properties":{"SandboxId":"RETAIL","UserTokens":[string(&xbox,"Token")?]},"RelyingParty":"rp://api.minecraftservices.com/","TokenType":"JWT"})).send()?.error_for_status()?.json()?;
    let minecraft:Value=client.post("https://api.minecraftservices.com/authentication/login_with_xbox").json(&json!({"identityToken":format!("XBL3.0 x={};{}",string(&xsts["DisplayClaims"]["xui"][0],"uhs")?,string(&xsts,"Token")?)})).send()?.error_for_status()?.json()?;
    let token = string(&minecraft, "access_token")?.to_owned();
    let ownership: Value = client
        .get("https://api.minecraftservices.com/entitlements/mcstore")
        .bearer_auth(&token)
        .send()?
        .error_for_status()?
        .json()?;
    if !ownership["items"].as_array().is_some_and(|a| {
        a.iter().any(|item| {
            matches!(
                item["name"].as_str(),
                Some("game_minecraft" | "product_minecraft")
            )
        })
    }) {
        bail!("Minecraft Java Edition ownership could not be verified");
    }
    let profile: Value = client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&token)
        .send()?
        .error_for_status()?
        .json()?;
    Ok(Session {
        account: Account {
            name: string(&profile, "name")?.into(),
            uuid: string(&profile, "id")?.into(),
            verified: now(),
        },
        token,
        expiry: now() + minecraft["expires_in"].as_i64().unwrap_or(3600),
    })
}
