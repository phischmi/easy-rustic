//! Creating the bucket, which rustic does not do. A single signed S3
//! `CreateBucket` request (AWS Signature V4, path style like opendal).

use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use super::error::{EngineError, ErrorKind, classify};
use crate::config::RusticConfig;

/// Endpoint (`scheme://host[:port]`), bucket and path inside the bucket of an
/// `s3:` repository; `None` for other repositories.
pub fn parts(repo: &str) -> Option<Result<(String, String, String), EngineError>> {
    let rest = repo.strip_prefix("s3:")?;
    let url = if rest.contains("://") {
        rest.to_string()
    } else {
        format!("https://{rest}")
    };
    let (scheme, after) = url.split_once("://").unwrap_or(("https", &url));
    let (host, path) = after.split_once('/').unwrap_or((after, ""));
    let (bucket, root) = path.split_once('/').unwrap_or((path, ""));
    if host.is_empty() || bucket.is_empty() {
        return Some(Err(EngineError::new(
            ErrorKind::BadConfig,
            "RUSTIC_REPOSITORY: host or bucket missing",
        )));
    }
    Some(Ok((
        format!("{scheme}://{host}"),
        bucket.to_string(),
        root.trim_matches('/').to_string(),
    )))
}

pub fn region(cfg: &RusticConfig) -> &str {
    cfg.s3.region.as_deref().unwrap_or("us-east-1")
}

/// Creates the bucket. A bucket that exists already counts as success.
pub async fn create_bucket(cfg: &RusticConfig) -> Result<(), EngineError> {
    let Some(parts) = parts(&cfg.repository.0) else {
        return Ok(());
    };
    let (endpoint, bucket, _) = parts?;
    let (Some(key), Some(secret)) = (&cfg.s3.access_key_id, &cfg.s3.secret_access_key) else {
        return Err(EngineError::new(
            ErrorKind::AccessDenied,
            "no S3 access key to create the bucket",
        ));
    };
    let region = region(cfg);
    let body = if region == "us-east-1" {
        String::new()
    } else {
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
        )
    };
    let host = endpoint.split_once("://").map_or(&*endpoint, |(_, h)| h);
    let now = chrono::Utc::now();
    let headers = sign(&Request {
        host,
        path: &format!("/{bucket}"),
        body: &body,
        key: &key.0,
        secret: &secret.0,
        token: cfg.s3.session_token.as_ref().map(|t| t.0.as_str()),
        region,
        amz_date: &now.format("%Y%m%dT%H%M%SZ").to_string(),
    });
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| EngineError::new(ErrorKind::Other, e.to_string()))?;
    let mut req = client.put(format!("{endpoint}/{bucket}")).body(body);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| EngineError::new(ErrorKind::Unreachable, format!("create bucket: {e:#}")))?;
    let status = resp.status();
    if status.is_success() || status == reqwest::StatusCode::CONFLICT {
        tracing::info!(bucket, "bucket created or already there");
        return Ok(());
    }
    let text = resp.text().await.unwrap_or_default();
    let mut e = EngineError::new(
        match classify(&text) {
            ErrorKind::Other if status == reqwest::StatusCode::FORBIDDEN => ErrorKind::AccessDenied,
            k => k,
        },
        format!("create bucket {bucket}: HTTP {status}"),
    );
    e.details = crate::util::tail(&text, 4096);
    Err(e)
}

struct Request<'a> {
    host: &'a str,
    path: &'a str,
    body: &'a str,
    key: &'a str,
    secret: &'a str,
    token: Option<&'a str>,
    region: &'a str,
    amz_date: &'a str,
}

/// The headers of a signed PUT request without query string.
fn sign(r: &Request) -> Vec<(&'static str, String)> {
    let payload = hex(&Sha256::digest(r.body.as_bytes()));
    let mut headers = vec![
        ("host", r.host.to_string()),
        ("x-amz-content-sha256", payload.clone()),
        ("x-amz-date", r.amz_date.to_string()),
    ];
    if let Some(t) = r.token {
        headers.push(("x-amz-security-token", t.to_string()));
    }
    let signed = headers
        .iter()
        .map(|(k, _)| *k)
        .collect::<Vec<_>>()
        .join(";");
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let canonical = format!(
        "PUT\n{}\n\n{canonical_headers}\n{signed}\n{payload}",
        r.path
    );
    let date = &r.amz_date[..8];
    let scope = format!("{date}/{}/s3/aws4_request", r.region);
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
        r.amz_date,
        hex(&Sha256::digest(canonical.as_bytes()))
    );
    let mut k = hmac(format!("AWS4{}", r.secret).as_bytes(), date.as_bytes());
    for part in [r.region, "s3", "aws4_request"] {
        k = hmac(&k, part.as_bytes());
    }
    let signature = hex(&hmac(&k, to_sign.as_bytes()));
    headers.push((
        "authorization",
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}",
            r.key
        ),
    ));
    headers
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("any key length");
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_repository() {
        let (e, b, r) = parts("s3:https://s3.example.com/backup/nas/x")
            .unwrap()
            .unwrap();
        assert_eq!(
            (e.as_str(), b.as_str(), r.as_str()),
            ("https://s3.example.com", "backup", "nas/x")
        );
        let (e, b, r) = parts("s3:localhost:9000/b").unwrap().unwrap();
        assert_eq!(
            (e.as_str(), b.as_str(), r.as_str()),
            ("https://localhost:9000", "b", "")
        );
        assert!(parts("s3:https://host").unwrap().is_err());
        assert!(parts("/data/repo").is_none());
    }

    /// The signing-key example from the AWS Signature V4 documentation.
    #[test]
    fn signing_key_matches_aws() {
        let mut k = hmac(b"AWS4wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY", b"20120215");
        for part in ["us-east-1", "iam", "aws4_request"] {
            k = hmac(&k, part.as_bytes());
        }
        assert_eq!(
            hex(&k),
            "f4780e2d9f65fa895f9c67b32ce1baf0b0d8a43505a000a1a9e090d414db404d"
        );
    }
}
