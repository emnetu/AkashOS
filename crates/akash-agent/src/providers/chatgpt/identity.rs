use akash_kernel::Kernel;
use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header,
    jwk::{AlgorithmParameters, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse},
};
use serde::Deserialize;

use super::{Api, Call, ISSUER, Problem, body_bytes, check_status, transport};

#[derive(Deserialize)]
pub(super) struct Identity {
    pub(super) sub: String,
    iss: String,
    aud: serde_json::Value,
    azp: Option<String>,
    iat: i64,
    exp: i64,
    nbf: Option<i64>,
    nonce: Option<String>,
    email: Option<String>,
    email_verified: Option<bool>,
}

impl Identity {
    pub(super) fn account(&self) -> Option<String> {
        let email = self.email.as_ref()?;
        (self.email_verified == Some(true)
            && email.len() <= 254
            && email.contains('@')
            && email
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-+@".contains(&b)))
        .then(|| email.clone())
    }
}

impl Api {
    pub(super) async fn identity(
        &self,
        kernel: &dyn Kernel,
        token: &str,
        client: &str,
        nonce: &str,
        refresh: bool,
    ) -> Call<Identity> {
        let header = decode_header(token).map_err(|_| Problem::Authorization)?;
        let kid = header
            .kid
            .filter(|s| !s.is_empty())
            .ok_or(Problem::Authorization)?;
        if header.alg != Algorithm::RS256 {
            return Err(Problem::Authorization);
        }
        let response = self
            .client
            .get(self.auth_url("/.well-known/jwks.json"))
            .send()
            .await
            .map_err(transport)?;
        check_status(response.status())?;
        let keys: JwkSet = serde_json::from_slice(&body_bytes(response).await?)
            .map_err(|_| Problem::Authorization)?;
        let mut matching = keys
            .keys
            .iter()
            .filter(|k| k.common.key_id.as_deref() == Some(&kid));
        let key = matching.next().ok_or(Problem::Authorization)?;
        if matching.next().is_some()
            || !matches!(key.algorithm, AlgorithmParameters::RSA(_))
            || !matches!(key.common.key_algorithm, None | Some(KeyAlgorithm::RS256))
            || !matches!(
                key.common.public_key_use,
                None | Some(PublicKeyUse::Signature)
            )
            || key
                .common
                .key_operations
                .as_ref()
                .is_some_and(|ops| !ops.contains(&KeyOperations::Verify))
        {
            return Err(Problem::Authorization);
        }
        let key = DecodingKey::from_jwk(key).map_err(|_| Problem::Authorization)?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_required_spec_claims(&["iss", "aud", "sub", "exp"]);
        validation.set_issuer(&[ISSUER]);
        validation.set_audience(&[client]);
        // Check time below against the kernel clock, not the library's host clock.
        validation.validate_exp = false;
        let id = decode::<Identity>(token, &key, &validation)
            .map_err(|_| Problem::Authorization)?
            .claims;
        let now = kernel.now_ms().div_euclid(1_000);
        if id.iss != ISSUER
            || id.sub.trim().is_empty()
            || id.sub.len() > 255
            || id.exp <= now
            || id.iat > now.saturating_add(60)
            || id.iat >= id.exp
            || id.nbf.is_some_and(|t| t > now)
            || id.azp.as_deref().is_some_and(|azp| azp != client)
            || (id.aud.as_array().is_some_and(|a| a.len() > 1) && id.azp.is_none())
            || id.nonce.as_deref().map_or(!refresh, |n| n != nonce)
        {
            return Err(Problem::Authorization);
        }
        Ok(id)
    }
}
