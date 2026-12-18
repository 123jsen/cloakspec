//! A narrow test client for the standard Keycloak username and password form.
//! All secrets and cookies live inside a single disposable login.
use crate::{
    disposable::random,
    live::request,
    suite::{Case, Token},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::{
    Client, Url,
    header::{COOKIE, LOCATION, SET_COOKIE},
};
use ring::{digest, signature};
use serde_json::Value;

pub const CALLBACK: &str = "http://127.0.0.1:8808/cloakspec";
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("missing OIDC response field")
}
fn decode(data: &str) -> Result<Vec<u8>> {
    B64.decode(data).ok().context("invalid OIDC encoding")
}
fn object(data: &str) -> Result<Value> {
    crate::input::parse(&decode(data)?)
        .ok()
        .context("invalid OIDC object")
}

fn verify(
    token: &str,
    keys: &Value,
    issuer: &str,
    client: &str,
    nonce: Option<&str>,
) -> Result<Value> {
    let (body, sig) = token.rsplit_once('.').context("expected a signed JWT")?;
    let (header, payload) = body.split_once('.').context("incomplete JWT")?;
    let header = object(header)?;
    ensure!(header["alg"] == "RS256", "exercise supports RS256 only");
    let kid = field(&header, "kid")?;
    let mut matches = crate::config::list(&keys["keys"]).filter(|k| {
        k["kid"] == kid && k["kty"] == "RSA" && k["use"] == "sig" && k["alg"] == "RS256"
    });
    let key = matches.next().context("missing signing key")?;
    ensure!(matches.next().is_none(), "ambiguous signing key");
    let key = signature::RsaPublicKeyComponents {
        n: decode(field(key, "n")?)?,
        e: decode(field(key, "e")?)?,
    };
    key.verify(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        body.as_bytes(),
        &decode(sig)?,
    )
    .ok()
    .context("signature mismatch")?;
    let claims = object(payload)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    validate_claims(&claims, issuer, client, nonce, now)?;
    Ok(claims)
}

fn validate_claims(
    claims: &Value,
    issuer: &str,
    client: &str,
    nonce: Option<&str>,
    now: u64,
) -> Result<()> {
    ensure!(
        claims["iss"] == issuer
            && claims["azp"] == client
            && claims["exp"].as_u64().is_some_and(|exp| exp > now)
            && field(claims, "sub").is_ok(),
        "issuer, client, subject or expiry mismatch"
    );
    // The disposable issuer shares the host clock. Check every signed token
    // including the access token obtained during refresh.
    ensure!(
        claims
            .get("nbf")
            .is_none_or(|v| v.as_u64().is_some_and(|start| start <= now)),
        "invalid token start time"
    );
    if let Some(nonce) = nonce {
        ensure!(
            claims["iat"].as_u64().is_some_and(|issued| issued <= now),
            "missing or invalid ID token issuance time"
        );
        let audience = &claims["aud"];
        ensure!(
            claims["nonce"] == nonce
                && (audience == client
                    || audience.as_array().is_some_and(|values| {
                        values.iter().all(Value::is_string) && values.iter().any(|v| v == client)
                    })),
            "ID token audience or nonce mismatch"
        );
    }
    Ok(())
}

fn callback(location: &str, state: &str, issuer: &str) -> Result<String> {
    let url = Url::parse(location)
        .ok()
        .context("invalid login redirect")?;
    ensure!(
        location
            .split_once('?')
            .is_some_and(|(path, _)| path == CALLBACK)
            && url.fragment().is_none(),
        "unexpected login redirect. Check required actions and the exact test callback {CALLBACK}"
    );
    let mut params = std::collections::HashMap::new();
    for (k, v) in url.query_pairs() {
        ensure!(
            params.insert(k, v).is_none(),
            "duplicate authorization parameter"
        );
    }
    ensure!(
        params.get("state").is_some_and(|s| s == state)
            && params.get("iss").is_some_and(|s| s == issuer)
            && !params.contains_key("error"),
        "state or issuer mismatch"
    );
    Ok(params
        .get("code")
        .filter(|s| !s.is_empty())
        .context("missing authorization code")?
        .to_string())
}

pub struct Session {
    pub access: String,
    pub claims: Value,
    refresh: String,
    base: String,
    client: String,
    keys: Value,
    subject: String,
}

pub async fn login(http: &Client, issuer: &str, case: &Case, password: &str) -> Result<Session> {
    let user = case.user.as_deref().context("missing user")?;
    let client = case.client.as_str();
    let state = random()?;
    let nonce = random()?;
    let verifier = format!("{}{}", random()?, random()?);
    let challenge = B64.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
    let base = format!("{issuer}/protocol/openid-connect");
    let scope = format!("openid {}", case.scopes.join(" "));
    let page = http
        .get(format!("{base}/auth"))
        .query(&[
            ("client_id", client),
            ("redirect_uri", CALLBACK),
            ("response_type", "code"),
            ("scope", scope.trim()),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ])
        .send()
        .await
        .ok()
        .context("authorization request failed")?;
    ensure!(
        page.status() == 200,
        "expected standard Keycloak login form"
    );
    let cookies = page
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok()?.split(';').next())
        .collect::<Vec<_>>()
        .join("; ");
    let html = page.text().await.ok().context("missing login form")?;
    let action = html
        .split("<form")
        .skip(1)
        .filter_map(|s| s.split_once('>').map(|f| f.0))
        .find(|f| f.contains("kc-form-login"))
        .and_then(|s| s.split_once("action=\"")?.1.split_once('"'))
        .context("use the standard password form without extra authentication actions")?
        .0
        .replace("&amp;", "&");
    let target = Url::parse(&action).ok().context("invalid form action")?;
    ensure!(
        target.origin() == Url::parse(issuer)?.origin()
            && target.username().is_empty()
            && target.password().is_none()
            && target.fragment().is_none()
            && action
                .split_once('?')
                .is_some_and(|(p, _)| p == format!("{issuer}/login-actions/authenticate")),
        "unexpected form action"
    );
    let submitted = http
        .post(target)
        .header(COOKIE, cookies)
        .form(&[("username", user), ("password", password)])
        .send()
        .await
        .ok()
        .context("form request failed")?;
    ensure!(
        matches!(submitted.status().as_u16(), 302 | 303),
        "login did not complete. Check credentials, profile and required actions"
    );
    let mut locations = submitted.headers().get_all(LOCATION).iter();
    let location = locations
        .next()
        .and_then(|h| h.to_str().ok())
        .context("missing callback")?;
    ensure!(locations.next().is_none(), "ambiguous login callback");
    let code = callback(location, &state, issuer)?;
    let pair = request(
        http.post(format!("{base}/token")).form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", &code),
            ("redirect_uri", CALLBACK),
            ("code_verifier", &verifier),
        ]),
        "authorization code exchange",
    )
    .await?;
    let keys = request(http.get(format!("{base}/certs")), "signing keys").await?;
    let access = field(&pair, "access_token")?.to_string();
    let claims = verify(&access, &keys, issuer, client, None)?;
    let id = verify(
        field(&pair, "id_token")?,
        &keys,
        issuer,
        client,
        Some(&nonce),
    )?;
    let info = request(
        http.get(format!("{base}/userinfo")).bearer_auth(&access),
        "UserInfo",
    )
    .await?;
    ensure!(
        claims["sub"] == id["sub"] && claims["sub"] == info["sub"],
        "OIDC subjects differ"
    );
    let subject = field(&claims, "sub")?.to_string();
    let claims = match case.token {
        Token::Access => claims,
        Token::Id => id,
        Token::Userinfo => info,
    };
    Ok(Session {
        access,
        claims,
        refresh: field(&pair, "refresh_token")?.into(),
        base,
        client: client.to_string(),
        keys,
        subject,
    })
}

impl Session {
    pub async fn finish(&self, http: &Client, issuer: &str, rotation: bool) -> Result<()> {
        let token = format!("{}/token", self.base);
        let refresh = |v: &str| {
            http.post(&token).form(&[
                ("client_id", self.client.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", v),
            ])
        };
        let renewed = request(refresh(&self.refresh), "refresh").await?;
        let claims = verify(
            field(&renewed, "access_token")?,
            &self.keys,
            issuer,
            &self.client,
            None,
        )?;
        ensure!(claims["sub"] == self.subject, "refreshed subject changed");
        let next = field(&renewed, "refresh_token")?;
        ensure!(
            !rotation || next != self.refresh,
            "expected a new refresh token"
        );
        let logout = http
            .post(format!("{}/logout", self.base))
            .form(&[("client_id", self.client.as_str()), ("refresh_token", next)])
            .send()
            .await
            .ok()
            .context("logout failed")?;
        ensure!(logout.status() == 204, "expected logout completion");
        let denied = refresh(next)
            .send()
            .await
            .ok()
            .context("unable to check logout")?;
        ensure!(
            denied.status() == 400,
            "expected invalid_grant after logout"
        );
        let body = denied
            .bytes()
            .await
            .ok()
            .context("incomplete logout check")?;
        ensure!(logout_denied(&body), "expected invalid_grant after logout");
        Ok(())
    }
}

#[test]
fn redirect_binding() {
    let ok = format!("{CALLBACK}?state=s&code=c&iss=test");
    assert_eq!(callback(&ok, "s", "test").unwrap(), "c");
    for url in [
        format!("{ok}&code=x"),
        ok.replace("state=s", "state=z"),
        ok.replace("8808", "8809"),
        ok.replace("iss=test", "iss=b"),
    ] {
        assert!(callback(&url, "s", "test").is_err());
    }
}

fn logout_denied(body: &[u8]) -> bool {
    crate::input::parse(body).is_ok_and(|data| {
        data["error"] == "invalid_grant"
            && ["access_token", "id_token", "refresh_token"]
                .iter()
                .all(|key| data.get(*key).is_none())
    })
}

#[test]
fn signed_token_claims_need_valid_times_and_an_unambiguous_audience() {
    let valid = serde_json::json!({"iss":"local","sub":"test","azp":"app","nonce":"n",
        "aud":["app"],"exp":101,"iat":100,"nbf":100});
    let check = |v: &Value, nonce| validate_claims(v, "local", "app", nonce, 100);
    check(&valid, Some("n")).unwrap();
    for (key, value) in [
        ("exp", 100.into()),
        ("nbf", 101.into()),
        ("nbf", Value::Null),
        ("iat", 101.into()),
        ("iat", "100".into()),
        ("aud", serde_json::json!(["app", false])),
    ] {
        let mut changed = valid.clone();
        changed[key] = value;
        assert!(check(&changed, Some("n")).is_err());
        if matches!(key, "exp" | "nbf") {
            assert!(check(&changed, None).is_err());
        }
    }
    let mut access = valid;
    access.as_object_mut().unwrap().remove("nbf");
    access.as_object_mut().unwrap().remove("iat");
    check(&access, None).unwrap();
    assert!(check(&access, Some("n")).is_err());
}

#[test]
fn logout_requires_one_uncontradicted_error() {
    assert!(logout_denied(br#"{"error":"invalid_grant"}"#));
    for body in [
        r#"{"error":"a","error":"invalid_grant"}"#,
        r#"{"error":"invalid_grant","access_token":"discard"}"#,
        r#"{"error":"invalid_grant","refresh_token":null}"#,
        r#"{"error":"invalid_client"}"#,
        "null",
    ] {
        assert!(!logout_denied(body.as_bytes()));
    }
}
