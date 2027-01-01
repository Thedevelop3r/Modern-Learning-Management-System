//! Lightweight in-house S3 client built on `reqwest` and [`crate::sigv4`].
//!
//! Covers the exact operations Modern LMS uses against AWS S3, Cloudflare R2,
//! MinIO, and RustFS without pulling in `aws-sdk-s3`.

use std::time::Duration;

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderValue};

use crate::sigv4::{Credentials, aws_uri_encode, presign_url, sign_request};

/// Errors returned by [`S3Client`].
#[derive(Debug, thiserror::Error)]
pub enum S3Error {
    #[error("invalid S3 URL: {0}")]
    InvalidUrl(String),
    #[error("S3 HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("S3 returned HTTP {status}{}{}",
        code.as_deref().map(|c| format!(" ({c})")).unwrap_or_default(),
        message.as_deref().map(|m| format!(": {m}")).unwrap_or_default()
    )]
    Status {
        status: u16,
        code: Option<String>,
        message: Option<String>,
    },
}

impl S3Error {
    /// True when S3 reported 404 or `NoSuchBucket` / `NoSuchKey` / `NotFound`.
    pub fn is_not_found(&self) -> bool {
        match self {
            Self::Status { status, code, .. } => {
                *status == 404
                    || matches!(
                        code.as_deref(),
                        Some("NotFound" | "NoSuchBucket" | "NoSuchKey")
                    )
            }
            _ => false,
        }
    }

    /// True when a `CreateBucket` call raced with an identical bucket already
    /// owned by this account.
    pub fn is_bucket_already_owned_by_you(&self) -> bool {
        matches!(
            self,
            Self::Status {
                code: Some(code),
                ..
            } if code == "BucketAlreadyOwnedByYou"
        )
    }
}

/// Lightweight S3-compatible client.
#[derive(Clone, Debug)]
pub struct S3Client {
    http: reqwest::Client,
    endpoint: Option<String>,
    region: String,
    creds: Credentials,
    path_style: bool,
}

impl S3Client {
    /// Builds a new S3 client.
    ///
    /// Uses path-style URLs when a custom `endpoint` is configured (RustFS,
    /// MinIO, R2) and virtual-hosted style for standard AWS S3.
    pub fn new(
        endpoint: Option<String>,
        region: String,
        access_key_id: String,
        secret_access_key: String,
    ) -> Self {
        let path_style = endpoint.is_some();
        Self {
            http: reqwest::Client::new(),
            endpoint,
            region,
            creds: Credentials {
                access_key_id,
                secret_access_key,
            },
            path_style,
        }
    }

    /// Builds a bucket-level or object-level URL.
    pub(crate) fn build_url(
        &self,
        bucket: &str,
        key: Option<&str>,
        query: Option<&str>,
    ) -> Result<reqwest::Url, S3Error> {
        let base = if let Some(endpoint) = &self.endpoint {
            let trimmed = endpoint.trim_end_matches('/');
            format!("{trimmed}/{}", aws_uri_encode(bucket, true))
        } else if self.path_style {
            format!(
                "https://s3.{}.amazonaws.com/{}",
                self.region,
                aws_uri_encode(bucket, true)
            )
        } else {
            format!("https://{bucket}.s3.{}.amazonaws.com", self.region)
        };

        let mut full = match key {
            Some(k) => {
                let encoded_key = aws_uri_encode(k.trim_start_matches('/'), false);
                format!("{base}/{encoded_key}")
            }
            None => base,
        };

        if let Some(q) = query {
            full.push('?');
            full.push_str(q);
        }

        reqwest::Url::parse(&full).map_err(|err| S3Error::InvalidUrl(format!("{full}: {err}")))
    }

    async fn send_signed(
        &self,
        method: Method,
        url: reqwest::Url,
        content_type: Option<&str>,
        body: Vec<u8>,
    ) -> Result<reqwest::Response, S3Error> {
        let mut req = reqwest::Request::new(method, url);
        if let Some(ct) = content_type
            && let Ok(val) = HeaderValue::from_str(ct)
        {
            req.headers_mut().insert(CONTENT_TYPE, val);
        }
        sign_request(&mut req, &self.creds, &self.region, "s3", &body);
        if !body.is_empty() {
            *req.body_mut() = Some(reqwest::Body::from(body));
        }

        let resp = self.http.execute(req).await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let status_code = status.as_u16();
        let text = resp.text().await.unwrap_or_default();
        Err(S3Error::Status {
            status: status_code,
            code: extract_xml_tag(&text, "Code"),
            message: extract_xml_tag(&text, "Message"),
        })
    }

    pub async fn head_bucket_req(&self, bucket: &str) -> Result<(), S3Error> {
        let url = self.build_url(bucket, None, None)?;
        self.send_signed(Method::HEAD, url, None, Vec::new()).await?;
        Ok(())
    }

    pub async fn create_bucket_req(&self, bucket: &str) -> Result<(), S3Error> {
        let url = self.build_url(bucket, None, None)?;
        let (content_type, body) = if self.region == "us-east-1" {
            (None, Vec::new())
        } else {
            let xml = format!(
                r#"<CreateBucketConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><LocationConstraint>{}</LocationConstraint></CreateBucketConfiguration>"#,
                xml_escape(&self.region)
            );
            (Some("application/xml"), xml.into_bytes())
        };
        self.send_signed(Method::PUT, url, content_type, body).await?;
        Ok(())
    }

    pub async fn put_bucket_encryption_kms(
        &self,
        bucket: &str,
        kms_key_id: &str,
    ) -> Result<(), S3Error> {
        let url = self.build_url(bucket, None, Some("encryption="))?;
        let xml = format!(
            r#"<ServerSideEncryptionConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Rule><ApplyServerSideEncryptionByDefault><SSEAlgorithm>aws:kms</SSEAlgorithm><KMSMasterKeyID>{}</KMSMasterKeyID></ApplyServerSideEncryptionByDefault></Rule></ServerSideEncryptionConfiguration>"#,
            xml_escape(kms_key_id)
        );
        self.send_signed(Method::PUT, url, Some("application/xml"), xml.into_bytes())
            .await?;
        Ok(())
    }

    pub async fn put_object_bytes(
        &self,
        bucket: &str,
        key: &str,
        content_type: Option<&str>,
        body: Vec<u8>,
    ) -> Result<(), S3Error> {
        let url = self.build_url(bucket, Some(key), None)?;
        self.send_signed(Method::PUT, url, content_type, body).await?;
        Ok(())
    }

    pub async fn get_object_bytes(&self, bucket: &str, key: &str) -> Result<Vec<u8>, S3Error> {
        let url = self.build_url(bucket, Some(key), None)?;
        let resp = self.send_signed(Method::GET, url, None, Vec::new()).await?;
        let bytes = resp.bytes().await?;
        Ok(bytes.to_vec())
    }

    pub async fn head_object_req(&self, bucket: &str, key: &str) -> Result<(), S3Error> {
        let url = self.build_url(bucket, Some(key), None)?;
        self.send_signed(Method::HEAD, url, None, Vec::new()).await?;
        Ok(())
    }

    pub async fn delete_object_req(&self, bucket: &str, key: &str) -> Result<(), S3Error> {
        let url = self.build_url(bucket, Some(key), None)?;
        self.send_signed(Method::DELETE, url, None, Vec::new()).await?;
        Ok(())
    }

    pub fn presign_get(
        &self,
        bucket: &str,
        key: &str,
        expires_in: Duration,
    ) -> Result<String, S3Error> {
        let url = self.build_url(bucket, Some(key), None)?;
        Ok(presign_url("GET", &url, &self.creds, &self.region, "s3", expires_in, &[]).to_string())
    }

    pub fn presign_put(
        &self,
        bucket: &str,
        key: &str,
        content_type: &str,
        expires_in: Duration,
    ) -> Result<String, S3Error> {
        let url = self.build_url(bucket, Some(key), None)?;
        Ok(presign_url(
            "PUT",
            &url,
            &self.creds,
            &self.region,
            "s3",
            expires_in,
            &[("content-type", content_type)],
        )
        .to_string())
    }

    // -----------------------------------------------------------------------
    // Ergonomic fluent builders matching existing call sites across bins/tests
    // -----------------------------------------------------------------------

    pub fn head_bucket(&self) -> HeadBucketBuilder<'_> {
        HeadBucketBuilder {
            client: self,
            bucket: String::new(),
        }
    }

    pub fn head_object(&self) -> HeadObjectBuilder<'_> {
        HeadObjectBuilder {
            client: self,
            bucket: String::new(),
            key: String::new(),
        }
    }

    pub fn put_object(&self) -> PutObjectBuilder<'_> {
        PutObjectBuilder {
            client: self,
            bucket: String::new(),
            key: String::new(),
            content_type: None,
            body: Vec::new(),
        }
    }

    pub fn get_object(&self) -> GetObjectBuilder<'_> {
        GetObjectBuilder {
            client: self,
            bucket: String::new(),
            key: String::new(),
        }
    }

    pub fn delete_object(&self) -> DeleteObjectBuilder<'_> {
        DeleteObjectBuilder {
            client: self,
            bucket: String::new(),
            key: String::new(),
        }
    }
}

pub struct HeadBucketBuilder<'a> {
    client: &'a S3Client,
    bucket: String,
}

impl<'a> HeadBucketBuilder<'a> {
    pub fn bucket(mut self, bucket: impl Into<String>) -> Self {
        self.bucket = bucket.into();
        self
    }

    pub async fn send(self) -> Result<(), S3Error> {
        self.client.head_bucket_req(&self.bucket).await
    }
}

pub struct HeadObjectBuilder<'a> {
    client: &'a S3Client,
    bucket: String,
    key: String,
}

impl<'a> HeadObjectBuilder<'a> {
    pub fn bucket(mut self, bucket: impl Into<String>) -> Self {
        self.bucket = bucket.into();
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub async fn send(self) -> Result<(), S3Error> {
        self.client.head_object_req(&self.bucket, &self.key).await
    }
}

pub struct PutObjectBuilder<'a> {
    client: &'a S3Client,
    bucket: String,
    key: String,
    content_type: Option<String>,
    body: Vec<u8>,
}

impl<'a> PutObjectBuilder<'a> {
    pub fn bucket(mut self, bucket: impl Into<String>) -> Self {
        self.bucket = bucket.into();
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }

    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }

    pub async fn send(self) -> Result<(), S3Error> {
        self.client
            .put_object_bytes(
                &self.bucket,
                &self.key,
                self.content_type.as_deref(),
                self.body,
            )
            .await
    }
}

pub struct GetObjectBuilder<'a> {
    client: &'a S3Client,
    bucket: String,
    key: String,
}

impl<'a> GetObjectBuilder<'a> {
    pub fn bucket(mut self, bucket: impl Into<String>) -> Self {
        self.bucket = bucket.into();
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub async fn send(self) -> Result<GetObjectOutput, S3Error> {
        let bytes = self.client.get_object_bytes(&self.bucket, &self.key).await?;
        Ok(GetObjectOutput {
            body: ObjectBody { bytes },
        })
    }
}

pub struct GetObjectOutput {
    pub body: ObjectBody,
}

pub struct ObjectBody {
    bytes: Vec<u8>,
}

impl ObjectBody {
    pub async fn collect(self) -> Result<CollectedBody, S3Error> {
        Ok(CollectedBody { bytes: self.bytes })
    }
}

pub struct CollectedBody {
    bytes: Vec<u8>,
}

impl CollectedBody {
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

pub struct DeleteObjectBuilder<'a> {
    client: &'a S3Client,
    bucket: String,
    key: String,
}

impl<'a> DeleteObjectBuilder<'a> {
    pub fn bucket(mut self, bucket: impl Into<String>) -> Self {
        self.bucket = bucket.into();
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub async fn send(self) -> Result<(), S3Error> {
        self.client.delete_object_req(&self.bucket, &self.key).await
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    Some(rest[..end].to_owned())
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_path_style_for_custom_endpoint_and_virtual_hosted_for_aws() {
        let local = S3Client::new(
            Some("http://127.0.0.1:9000".into()),
            "us-east-1".into(),
            "ak".into(),
            "sk".into(),
        );
        assert_eq!(
            local
                .build_url("mlms-tenant-1", Some("docs/hello world.pdf"), None)
                .expect("url")
                .as_str(),
            "http://127.0.0.1:9000/mlms-tenant-1/docs/hello%20world.pdf"
        );

        let aws = S3Client::new(None, "eu-west-1".into(), "ak".into(), "sk".into());
        assert_eq!(
            aws.build_url("mlms-tenant-1", Some("docs/syllabus.pdf"), None)
                .expect("url")
                .as_str(),
            "https://mlms-tenant-1.s3.eu-west-1.amazonaws.com/docs/syllabus.pdf"
        );
    }

    #[test]
    fn parses_s3_xml_error_code_and_message() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Error>
  <Code>NoSuchKey</Code>
  <Message>The specified key does not exist.</Message>
</Error>"#;
        assert_eq!(extract_xml_tag(xml, "Code").as_deref(), Some("NoSuchKey"));
        assert_eq!(
            extract_xml_tag(xml, "Message").as_deref(),
            Some("The specified key does not exist.")
        );
    }
}
