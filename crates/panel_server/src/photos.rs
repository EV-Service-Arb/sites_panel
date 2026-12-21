//! Where the jobs' photos are kept ([`panel::job::PhotoStore`]), as `PANEL_PHOTOS` names it: a
//! directory (`local`), or an S3 bucket (`s3`: Cloudflare R2). Their bytes arrive sealed.

use std::time::Duration;

use axum::http::header;
use eyre::WrapErr;
use hmac::{KeyInit, Mac};
use jiff::Timestamp;
use panel::job::{LocalPhotos, PhotoStore};
use reqwest::{Method, StatusCode};
use sha2::{Digest, Sha256};
use url::Url;
use zeroize::Zeroizing;

pub enum Photos {
	Local(LocalPhotos),
	S3(Bucket),
}
impl PhotoStore for Photos {
	async fn put(&self, key: &str, sealed: Vec<u8>) -> eyre::Result<()> {
		match self {
			Self::Local(l) => l.put(key, sealed).await,
			Self::S3(b) => b.put(key, sealed).await,
		}
	}

	async fn get(&self, key: &str) -> eyre::Result<Option<Vec<u8>>> {
		match self {
			Self::Local(l) => l.get(key).await,
			Self::S3(b) => b.get(key).await,
		}
	}

	async fn delete(&self, key: &str) -> eyre::Result<()> {
		match self {
			Self::Local(l) => l.delete(key).await,
			Self::S3(b) => b.delete(key).await,
		}
	}
}
impl std::fmt::Debug for Photos {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Local(l) => write!(f, "{l:?}"),
			Self::S3(b) => write!(f, "s3 {} bucket {}", b.endpoint, b.bucket),
		}
	}
}

/// An S3 bucket, its requests signed with AWS Signature V4, path-style.
pub struct Bucket {
	http: reqwest::Client,
	endpoint: Url,
	bucket: String,
	region: String,
	key_id: String,
	secret: Zeroizing<String>,
}
impl Bucket {
	pub fn try_new(endpoint: &str, bucket: &str, region: &str, key_id: &str, secret: &str) -> eyre::Result<Self> {
		let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
		let endpoint = Url::parse(endpoint).wrap_err("PANEL_PHOTOS_S3_ENDPOINT")?;
		eyre::ensure!(
			endpoint.scheme() == "https" && endpoint.path() == "/",
			"PANEL_PHOTOS_S3_ENDPOINT is an https origin, e.g. https://<account>.r2.cloudflarestorage.com"
		);
		eyre::ensure!(
			!bucket.is_empty() && bucket.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
			"PANEL_PHOTOS_S3_BUCKET is a bucket name"
		);
		let http = reqwest::Client::builder()
			.connect_timeout(Duration::from_secs(5))
			.timeout(Duration::from_secs(20))
			.redirect(reqwest::redirect::Policy::none())
			.build()?;
		Ok(Self {
			http,
			endpoint,
			bucket: bucket.to_owned(),
			region: region.to_owned(),
			key_id: key_id.to_owned(),
			secret: Zeroizing::new(secret.to_owned()),
		})
	}

	async fn call(&self, method: Method, key: &str, body: Vec<u8>) -> eyre::Result<reqwest::Response> {
		eyre::ensure!(uuid::Uuid::try_parse(key).is_ok(), "photo key {key:?} is no photo id");
		let url = self.endpoint.join(&format!("{}/{key}", self.bucket))?;
		let host = url.host_str().expect("an https URL has a host");
		let host = match url.port() {
			Some(p) => format!("{host}:{p}"),
			None => host.to_owned(),
		};
		let hash = hex::encode(Sha256::digest(&body));
		let amz_date = Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
		let auth = authorization(
			&Signing {
				key_id: &self.key_id,
				secret: &self.secret,
				region: &self.region,
				amz_date: &amz_date,
			},
			method.as_str(),
			url.path(),
			&[("host", &host), ("x-amz-content-sha256", &hash), ("x-amz-date", &amz_date)],
			&hash,
		);
		self.http
			.request(method.clone(), url)
			.header("x-amz-content-sha256", hash)
			.header("x-amz-date", amz_date)
			.header(header::AUTHORIZATION, auth)
			.body(body)
			.send()
			.await
			.wrap_err_with(|| format!("{method} photo {key}: no answer from the bucket"))
	}

	async fn put(&self, key: &str, sealed: Vec<u8>) -> eyre::Result<()> {
		let res = self.call(Method::PUT, key, sealed).await?;
		refused(res, "PUT", key).await
	}

	async fn get(&self, key: &str) -> eyre::Result<Option<Vec<u8>>> {
		let res = self.call(Method::GET, key, Vec::new()).await?;
		if res.status() == StatusCode::NOT_FOUND {
			return Ok(None);
		}
		if !res.status().is_success() {
			return refused(res, "GET", key).await.map(|()| None);
		}
		Ok(Some(res.bytes().await.wrap_err_with(|| format!("reading photo {key} from the bucket"))?.to_vec()))
	}

	async fn delete(&self, key: &str) -> eyre::Result<()> {
		let res = self.call(Method::DELETE, key, Vec::new()).await?;
		if res.status() == StatusCode::NOT_FOUND {
			return Ok(());
		}
		refused(res, "DELETE", key).await
	}
}

/// Ok for a success; the bucket's answer as the error else.
async fn refused(res: reqwest::Response, method: &str, key: &str) -> eyre::Result<()> {
	let status = res.status();
	if status.is_success() {
		return Ok(());
	}
	let said = res.text().await.unwrap_or_default(); //IGNORED_ERROR: a body that cannot be read still leaves the status to report
	eyre::bail!("{method} photo {key}: the bucket answered {status}: {}", said.chars().take(300).collect::<String>())
}

struct Signing<'a> {
	key_id: &'a str,
	secret: &'a str,
	region: &'a str,
	/// `YYYYMMDDTHHMMSSZ`.
	amz_date: &'a str,
}

/// The `Authorization` of a request with no query, signing `headers` (lowercase names, sorted).
fn authorization(s: &Signing<'_>, method: &str, path: &str, headers: &[(&str, &str)], payload_hash: &str) -> String {
	let hmac = |key: &[u8], data: &str| {
		let mut mac = <hmac::Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
		mac.update(data.as_bytes());
		mac.finalize().into_bytes().to_vec()
	};
	let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{}\n", v.trim())).collect();
	let signed: Vec<&str> = headers.iter().map(|(k, _)| *k).collect();
	let signed = signed.join(";");
	let request = format!("{method}\n{path}\n\n{canonical_headers}\n{signed}\n{payload_hash}");
	let day = &s.amz_date[..8];
	let scope = format!("{day}/{}/s3/aws4_request", s.region);
	let to_sign = format!("AWS4-HMAC-SHA256\n{}\n{scope}\n{}", s.amz_date, hex::encode(Sha256::digest(request.as_bytes())));
	let key = hmac(&hmac(&hmac(&hmac(format!("AWS4{}", s.secret).as_bytes(), day), s.region), "s3"), "aws4_request");
	format!(
		"AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={}",
		s.key_id,
		hex::encode(hmac(&key, &to_sign))
	)
}

#[cfg(test)]
mod tests {
	use super::{Signing, authorization};

	/// AWS's own example, "GET Object" in the S3 API reference (Signature Version 4, header).
	#[test]
	fn signs_as_aws_does() {
		let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
		let s = Signing {
			key_id: "AKIAIOSFODNN7EXAMPLE",
			secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
			region: "us-east-1",
			amz_date: "20130524T000000Z",
		};
		let headers = [
			("host", "examplebucket.s3.amazonaws.com"),
			("range", "bytes=0-9"),
			("x-amz-content-sha256", empty),
			("x-amz-date", "20130524T000000Z"),
		];
		assert_eq!(
			authorization(&s, "GET", "/test.txt", &headers, empty),
			"AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
			 SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
		);
	}
}
